//! `todayd-session <listen address>`: the host's sessions and its part of
//! the control plane (lib.rs). Its settings are in the environment
//! (`Settings::from`, `NitroPods::from`).

use todayd_nitro_session::{Host, NitroPods, Settings, serve};

fn main() -> std::io::Result<()> {
    let mut args = std::env::args().skip(1);
    let (Some(listen), None) = (args.next(), args.next()) else {
        eprintln!("Usage: todayd-session <listen address>");
        std::process::exit(2);
    };
    let env = |name: &str| std::env::var(name).ok().filter(|value| !value.is_empty());
    let host = Settings::from(env).and_then(|settings| Host::new(settings, Box::new(NitroPods::from(env)?))).unwrap_or_else(|why| {
        eprintln!("todayd-session: {why}");
        std::process::exit(2);
    });
    tokio::runtime::Builder::new_multi_thread().enable_all().build()?.block_on(async move {
        let listener = tokio::net::TcpListener::bind(&listen).await?;
        eprintln!("todayd-session on {listen}: {}", host.said());
        serve(listener, host).await
    })
}
