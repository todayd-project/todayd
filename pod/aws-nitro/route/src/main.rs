//! `todayd-route`: the router of the sandboxes' TLS connections, a host's
//! or the front (lib.rs). Its settings are in the environment
//! (`Settings::from_env`).

use std::io;

use tokio::net::TcpListener;
use todayd_nitro_route::{Control, Hosts, Locate, Role, Router, Routes, Settings, health, serve};

fn main() -> io::Result<()> {
    let settings = Settings::from_env().unwrap_or_else(|why| {
        eprintln!("todayd-route: {why}");
        std::process::exit(2);
    });
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (listen, file) = match (settings.role, settings.control.is_some(), args.as_slice()) {
        (Role::Front, true, [listen]) => (listen.clone(), None),
        (_, false, [listen, file]) => (listen.clone(), Some(file.clone())),
        _ => {
            eprintln!("Usage: todayd-route <listen address> <routes file>, or with TODAYD_ROUTE_ROLE=front, <listen address> <hosts file>, or with TODAYD_ROUTE_CONTROL too, <listen address>");
            std::process::exit(2);
        }
    };
    let (locate, what): (Box<dyn Locate>, _) = match (settings.role, &settings.control, file) {
        (Role::Front, Some(control), _) => (Box::new(Control::new(control.clone(), settings.ask_wait, settings.found_for, settings.not_found_for)), format!("the front, asking the control plane at {control}")),
        (Role::Front, None, Some(file)) => (Box::new(Hosts::new(file.clone().into(), settings.ask_wait, settings.found_for, settings.not_found_for)), format!("the front, hosts in {file}")),
        (_, _, Some(file)) => (Box::new(Routes(file.clone().into())), format!("routes in {file}")),
        (_, _, None) => unreachable!("a router without the control plane has a file"),
    };
    if settings.role == Role::Front && settings.ask_wait >= settings.refuse_after {
        eprintln!("todayd-route: the ask's wait ({} ms) isn't under the refusal's ({} ms): a host that doesn't answer shows in when a name is refused", settings.ask_wait.as_millis(), settings.refuse_after.as_millis());
    }
    let checks = settings.health.clone();
    let router = Router::new(settings, locate);
    tokio::runtime::Builder::new_multi_thread().enable_all().build()?.block_on(async move {
        let listener = TcpListener::bind(&listen).await?;
        if let Some(checks) = checks {
            tokio::spawn(health(TcpListener::bind(&checks).await?));
            eprintln!("todayd-route: health checks on {checks}");
        }
        eprintln!("todayd-route on {listen}, {what}; {}", router.said());
        serve(listener, router).await
    })
}
