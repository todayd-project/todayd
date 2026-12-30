//! The names a hosted pod is reached by (its control plane's, and its own
//! on the front), looked up, with the last address that proved good kept
//! for when a lookup fails (docs/areas/private-pod.md, "A name that isn't
//! found").
//!
//! A computer back from sleep asks for a name a moment before its network
//! is there, and the system may keep that failure for over a minute: every
//! try after it was told "no such name" while the internet worked.
//!
//! An address is trusted for nothing here. It is kept only once what
//! answered there had proved itself (the control plane by its certificate,
//! over https; a pod by its attestation), and what answers the next time
//! proves itself again. DNS is always asked first. A name reached over
//! plain http is never kept: there the lookup is what says the address is
//! a private one (`client::check_transport`). In memory only: a restart
//! forgets it.

use std::{
    collections::HashMap,
    future::Future,
    io,
    net::{IpAddr, SocketAddr},
    pin::Pin,
    sync::{Arc, Mutex},
};

use reqwest::dns::{Addrs, Name, Resolve, Resolving};

pub type Found = Pin<Box<dyn Future<Output = io::Result<Vec<IpAddr>>> + Send>>;
/// Asks for a name's addresses: the system, or a test's stand-in.
pub type Lookup = Arc<dyn Fn(String) -> Found + Send + Sync>;

#[derive(Clone)]
pub struct Names {
    lookup: Lookup,
    good: Arc<Mutex<HashMap<String, IpAddr>>>,
}

impl Names {
    /// Names looked up by the system.
    pub fn system() -> Self {
        Self::by(Arc::new(|name| Box::pin(async move { Ok(tokio::net::lookup_host((name.as_str(), 0)).await?.map(|found| found.ip()).collect()) })))
    }

    pub fn by(lookup: Lookup) -> Self {
        Self { lookup, good: Arc::default() }
    }

    /// The addresses of `name` as DNS has them now; when it has none, the
    /// last that proved good.
    pub async fn find(&self, name: &str) -> io::Result<Vec<IpAddr>> {
        let failed = match (self.lookup)(name.to_owned()).await {
            Ok(found) if !found.is_empty() => return Ok(found),
            Ok(_) => io::Error::new(io::ErrorKind::NotFound, "no such address"),
            Err(e) => e,
        };
        let kept = self.good.lock().unwrap().get(&name.to_ascii_lowercase()).copied();
        kept.map(|address| vec![address]).ok_or(failed)
    }

    /// What answered for `name` at `address` proved to be it.
    pub fn keep(&self, name: &str, address: IpAddr) {
        self.good.lock().unwrap().insert(name.to_ascii_lowercase(), address);
    }

    /// An answer came from `url`, at `address`: over https its certificate
    /// was checked, and the address is kept; over http nothing was.
    pub fn answered(&self, url: &reqwest::Url, address: Option<SocketAddr>) {
        if url.scheme() == "https"
            && let (Some(name), Some(address)) = (url.domain(), address)
        {
            self.keep(name, address.ip());
        }
    }
}

impl Resolve for Names {
    fn resolve(&self, name: Name) -> Resolving {
        let names = self.clone();
        Box::pin(async move {
            let found = names.find(name.as_str()).await?;
            // Port 0: the URL's own is used.
            Ok(Box::new(found.into_iter().map(|address| SocketAddr::new(address, 0))) as Addrs)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Names whose DNS says what `says` holds; `None`: it fails.
    fn names(says: &Arc<Mutex<Option<Vec<IpAddr>>>>) -> Names {
        let says = says.clone();
        Names::by(Arc::new(move |_| {
            let said = says.lock().unwrap().clone().ok_or_else(|| io::Error::other("no network"));
            Box::pin(async move { said })
        }))
    }

    fn ip(last: u8) -> IpAddr {
        IpAddr::from([192, 0, 2, last])
    }

    #[tokio::test]
    async fn a_lookup_that_fails_gives_the_last_address_that_proved_good_and_dns_goes_first() {
        let says = Arc::new(Mutex::new(Some(vec![ip(1)])));
        let names = names(&says);
        // Found is not yet proved: a lookup alone keeps nothing.
        assert_eq!(names.find("api.example.com").await.unwrap(), [ip(1)]);
        *says.lock().unwrap() = None;
        assert_eq!(names.find("api.example.com").await.unwrap_err().to_string(), "no network");

        names.keep("api.example.com", ip(1));
        assert_eq!(names.find("API.example.com").await.unwrap(), [ip(1)]);
        *says.lock().unwrap() = Some(vec![]);
        assert_eq!(names.find("api.example.com").await.unwrap(), [ip(1)]);
        assert!(names.find("other.example.com").await.is_err());

        *says.lock().unwrap() = Some(vec![ip(2)]);
        assert_eq!(names.find("api.example.com").await.unwrap(), [ip(2)]);
    }

    #[tokio::test]
    async fn only_an_answer_over_https_keeps_its_address() {
        let names = names(&Arc::default());
        let at = Some(SocketAddr::new(ip(1), 443));
        names.answered(&"http://api.example.com/session".parse().unwrap(), at);
        names.answered(&"https://api.example.com/session".parse().unwrap(), None);
        assert!(names.find("api.example.com").await.is_err());
        names.answered(&"https://api.example.com/session".parse().unwrap(), at);
        assert_eq!(names.find("api.example.com").await.unwrap(), [ip(1)]);
    }
}
