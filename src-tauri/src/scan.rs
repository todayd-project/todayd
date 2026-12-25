//! A pod's code scanned with an iPhone's camera, as Google's scanner does it
//! on Android (`PodCodePlugin` in Kotlin): a screen of its own over the app,
//! the camera on until a QR code is seen or Cancel is pressed. AVFoundation
//! and UIKit are called from here, as in ios.rs.

use std::{
    cell::RefCell,
    ffi::{CStr, c_char},
    ptr::null_mut,
};

use block2::{Block, RcBlock};
use objc2::{
    AnyThread, DefinedClass, class, define_class, msg_send,
    rc::Retained,
    runtime::{AnyObject, Bool, NSObject},
    sel,
};
use objc2_core_foundation::CGRect;
use todayd_core::journal::{Error, Result};
use tokio::sync::oneshot;

type Answer = oneshot::Sender<Result<Option<String>>>;

/// `AVMediaTypeVideo`, `AVMetadataObjectTypeQRCode`, `AVLayerVideoGravityResizeAspectFill`: their values.
const VIDEO: &CStr = c"vide";
const QR: &CStr = c"org.iso.QRCode";
const FILL: &CStr = c"AVLayerVideoGravityResizeAspectFill";

/// `AVAuthorizationStatus`.
const NOT_ASKED: isize = 0;
const ALLOWED: isize = 3;

unsafe extern "C" {
    #[link_name = "_dispatch_main_q"]
    static MAIN_QUEUE: AnyObject;
}

thread_local! {
    /// The scanner on the screen, on the main thread: the camera and the button hold it only weakly.
    static OPEN: RefCell<Option<Retained<Scanner>>> = const { RefCell::new(None) };
}

struct Held {
    session: Retained<AnyObject>,
    screen: Retained<AnyObject>,
    answer: RefCell<Option<Answer>>,
}

define_class!(
    // SAFETY: NSObject asks nothing of its subclasses, and Scanner has no `Drop`.
    #[unsafe(super(NSObject))]
    #[ivars = Held]
    struct Scanner;

    impl Scanner {
        /// `AVCaptureMetadataOutputObjectsDelegate`, on the main queue.
        #[unsafe(method(captureOutput:didOutputMetadataObjects:fromConnection:))]
        fn seen(&self, _output: *mut AnyObject, objects: *mut AnyObject, _connection: *mut AnyObject) {
            // SAFETY: an array of the one kind asked for, QR codes, which have a `stringValue`, null for one that isn't text.
            let code = unsafe {
                let first: *mut AnyObject = msg_send![objects, firstObject];
                let text: *mut AnyObject = msg_send![first, stringValue];
                let bytes: *const c_char = msg_send![text, UTF8String];
                (!bytes.is_null()).then(|| CStr::from_ptr(bytes).to_string_lossy().into_owned())
            };
            if code.is_some() {
                self.close(code);
            }
        }

        #[unsafe(method(cancel:))]
        fn cancel(&self, _sender: *mut AnyObject) {
            self.close(None);
        }
    }
);

impl Scanner {
    /// The camera off, the screen gone, and what was seen told, once.
    fn close(&self, code: Option<String>) {
        let Some(answer) = self.ivars().answer.borrow_mut().take() else { return };
        run(&self.ivars().session, false);
        // SAFETY: on the main thread, as every call of this class is.
        unsafe {
            let _: () = msg_send![&*self.ivars().screen, dismissViewControllerAnimated: true, completion: None::<&Block<dyn Fn()>>];
        }
        let _ = answer.send(Ok(code));
        // After this call returns: it is this object's own.
        OPEN.with(|open| {
            if let Some(scanner) = open.borrow_mut().take() {
                // SAFETY: a live object; released by the run loop, not here.
                let _ = Retained::autorelease_ptr(scanner);
            }
        });
    }
}

/// The camera's session on another thread: starting and stopping block, and may be called from any.
fn run(session: &Retained<AnyObject>, on: bool) {
    struct Session(Retained<AnyObject>);
    // SAFETY: `startRunning` and `stopRunning` may be called off the main thread, as Apple says to.
    unsafe impl Send for Session {}
    impl Session {
        fn run(&self, on: bool) {
            unsafe {
                if on {
                    let _: () = msg_send![&*self.0, startRunning];
                } else {
                    let _: () = msg_send![&*self.0, stopRunning];
                }
            }
        }
    }
    let session = Session(session.clone());
    std::thread::spawn(move || session.run(on));
}

fn failed(why: &str) -> Error {
    Error::new("private_pod", why)
}

/// Asks for the camera the first time; an error when it isn't allowed.
async fn allowed() -> Result<()> {
    let (tell, told) = oneshot::channel();
    // SAFETY: class methods of AVCaptureDevice, for any thread; the block is copied by the call.
    let status: isize = unsafe {
        let video = text(VIDEO);
        let status: isize = msg_send![class!(AVCaptureDevice), authorizationStatusForMediaType: &*video];
        if status == NOT_ASKED {
            let tell = std::sync::Mutex::new(Some(tell));
            let answered = RcBlock::new(move |yes: Bool| {
                if let Some(tell) = tell.lock().unwrap().take() {
                    let _ = tell.send(yes.as_bool());
                }
            });
            let _: () = msg_send![class!(AVCaptureDevice), requestAccessForMediaType: &*video, completionHandler: &*answered];
        }
        status
    };
    let yes = status == ALLOWED || (status == NOT_ASKED && told.await.unwrap_or(false));
    if yes { Ok(()) } else { Err(failed("Todayd isn't allowed to use the camera. Allow it in the phone's Settings, under Todayd.")) }
}

/// Scans a code; none if I backed out.
pub async fn scan(window: tauri::WebviewWindow) -> Result<Option<String>> {
    if !SIMULATOR {
        allowed().await?;
    }
    let (answer, answered) = oneshot::channel();
    window.with_webview(move |webview| open(webview.inner().cast(), answer)).map_err(|e| Error::new("io", e.to_string()))?;
    answered.await.unwrap_or(Ok(None))
}

/// The simulator has no camera: the screen shows all the same, black, to be looked at.
const SIMULATOR: bool = cfg!(target_abi = "sim");

/// SAFETY for the callers: made from a constant, autoreleased by nobody else.
fn text(words: &CStr) -> Retained<AnyObject> {
    // SAFETY: a UTF-8 C string that outlives the call, which copies it.
    unsafe { msg_send![class!(NSString), stringWithUTF8String: words.as_ptr()] }
}

/// The scanner's screen over the app's, on the main thread.
fn open(page: *mut AnyObject, answer: Answer) {
    // SAFETY: on the main thread (`with_webview`); public UIKit and AVFoundation of iOS 11 or
    // before, with the types they declare.
    unsafe {
        let session: Retained<AnyObject> = msg_send![class!(AVCaptureSession), new];
        if !SIMULATOR {
            let device: *mut AnyObject = msg_send![class!(AVCaptureDevice), defaultDeviceWithMediaType: &*text(VIDEO)];
            if device.is_null() {
                let _ = answer.send(Err(failed("This device has no camera to scan with")));
                return;
            }
            let input: *mut AnyObject = msg_send![class!(AVCaptureDeviceInput), deviceInputWithDevice: device, error: null_mut::<*mut AnyObject>()];
            let takes = !input.is_null() && msg_send![&*session, canAddInput: input];
            if !takes {
                let _ = answer.send(Err(failed("The camera couldn't be opened")));
                return;
            }
            let _: () = msg_send![&*session, addInput: input];
        }
        let output: Retained<AnyObject> = msg_send![class!(AVCaptureMetadataOutput), new];
        let _: () = msg_send![&*session, addOutput: &*output];

        // The screen: the camera's picture whole, what to do over it, and Cancel under a thumb.
        let screen: Retained<AnyObject> = msg_send![class!(UIViewController), new];
        // UIModalPresentationFullScreen: a sheet could be pulled down with no word to us.
        let _: () = msg_send![&*screen, setModalPresentationStyle: 0isize];
        let view: *mut AnyObject = msg_send![&*screen, view];
        let black: *mut AnyObject = msg_send![class!(UIColor), blackColor];
        let white: *mut AnyObject = msg_send![class!(UIColor), whiteColor];
        let _: () = msg_send![view, setBackgroundColor: black];
        let window: *mut AnyObject = msg_send![page, window];
        let whole: CGRect = msg_send![window, bounds];
        let picture: *mut AnyObject = msg_send![class!(AVCaptureVideoPreviewLayer), layerWithSession: &*session];
        let _: () = msg_send![picture, setVideoGravity: &*text(FILL)];
        let _: () = msg_send![picture, setFrame: whole];
        let layer: *mut AnyObject = msg_send![view, layer];
        let _: () = msg_send![layer, addSublayer: picture];

        let words: Retained<AnyObject> = msg_send![class!(UILabel), new];
        let _: () = msg_send![&*words, setText: &*text(c"Point at the code on your other device")];
        let _: () = msg_send![&*words, setTextColor: white];
        let _: () = msg_send![&*words, setTextAlignment: 1isize];
        let _: () = msg_send![&*words, setNumberOfLines: 0isize];
        let cancel: *mut AnyObject = msg_send![class!(UIButton), buttonWithType: 1isize];
        let _: () = msg_send![cancel, setTitle: &*text(c"Cancel"), forState: 0usize];
        let _: () = msg_send![cancel, setTintColor: white];
        let dim: *mut AnyObject = msg_send![black, colorWithAlphaComponent: 0.6f64];
        for part in [Retained::as_ptr(&words).cast_mut(), cancel] {
            let _: () = msg_send![part, setBackgroundColor: dim];
            let _: () = msg_send![part, setTranslatesAutoresizingMaskIntoConstraints: false];
            let _: () = msg_send![view, addSubview: part];
            let safe: *mut AnyObject = msg_send![view, safeAreaLayoutGuide];
            let (a, b): (*mut AnyObject, *mut AnyObject) = (msg_send![part, leadingAnchor], msg_send![view, leadingAnchor]);
            crate::ios::pin(a, b);
            let (a, b): (*mut AnyObject, *mut AnyObject) = (msg_send![part, trailingAnchor], msg_send![view, trailingAnchor]);
            crate::ios::pin(a, b);
            let (a, b): (*mut AnyObject, *mut AnyObject) = if part == cancel { (msg_send![part, bottomAnchor], msg_send![safe, bottomAnchor]) } else { (msg_send![part, topAnchor], msg_send![safe, topAnchor]) };
            crate::ios::pin(a, b);
            let height: *mut AnyObject = msg_send![part, heightAnchor];
            let tall: *mut AnyObject = msg_send![height, constraintEqualToConstant: 56.0f64];
            let _: () = msg_send![tall, setActive: true];
        }

        let scanner = Scanner::alloc().set_ivars(Held { session: session.clone(), screen: screen.clone(), answer: RefCell::new(Some(answer)) });
        let scanner: Retained<Scanner> = msg_send![super(scanner), init];
        let _: () = msg_send![cancel, addTarget: &*scanner, action: sel!(cancel:), forControlEvents: 64usize];
        let _: () = msg_send![&*output, setMetadataObjectsDelegate: &*scanner, queue: &raw const MAIN_QUEUE];
        // Asked for only where the output has it: any other raises.
        let qr = text(QR);
        let kinds: *mut AnyObject = msg_send![&*output, availableMetadataObjectTypes];
        let reads: bool = msg_send![kinds, containsObject: &*qr];
        if reads {
            let only: *mut AnyObject = msg_send![class!(NSArray), arrayWithObject: &*qr];
            let _: () = msg_send![&*output, setMetadataObjectTypes: only];
        }
        OPEN.with(|open| *open.borrow_mut() = Some(scanner));
        let app: *mut AnyObject = msg_send![window, rootViewController];
        let _: () = msg_send![app, presentViewController: &*screen, animated: true, completion: None::<&Block<dyn Fn()>>];
        run(&session, true);
    }
}
