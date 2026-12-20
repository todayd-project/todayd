# Add project specific ProGuard rules here.
# You can control the set of applied configuration files using the
# proguardFiles setting in build.gradle.
#
# For more details, see
#   http://developer.android.com/guide/developing/tools/proguard.html

# If your project uses WebView with JS, uncomment the following
# and specify the fully qualified class name to the JavaScript interface
# class:
#-keepclassmembers class fqcn.of.javascript.interface.for.webview {
#   public *;
#}

# Uncomment this to preserve the line number information for
# debugging stack traces.
#-keepattributes SourceFile,LineNumberTable

# If you keep the line number information, uncomment this to
# hide the original source file name.
#-renamesourcefileattribute SourceFile
# MainActivity's initTls is found by name from Rust (src-tauri/src/lib.rs).
-keepclasseswithmembernames class * {
    native <methods>;
}

# The private pod's seal and open are called from Rust by name (private.rs).
-keep class dev.todayd.app.PodSecrets { *; }

# Google's code scanner (PodSecrets.kt), left as it is: minified, its own
# setup failed with a null before its screen opened, and kept it scans
# (2026-11-20).
-keep class com.google.mlkit.** { *; }
-keep class com.google.android.gms.internal.mlkit_code_scanner.** { *; }

# rustls-platform-verifier's Kotlin half is called from Rust by name.
-keep, includedescriptorclasses class org.rustls.platformverifier.** { *; }

# The notification plugin keeps its notifications as JSON through Jackson,
# which reads and writes the classes' fields by name (notifications epic).
-keep class app.tauri.notification.** { *; }
