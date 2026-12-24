//! Answers on a port. Cookies count for all ports of this computer, so a theme can make the
//! browser send some with each request, and those mustn't keep the person out.

use std::io;
use std::time::Duration;

use axum::Router;
use hyper::server::conn::http1;
use hyper_util::rt::TokioIo;
use hyper_util::service::TowerToHyperService;
use tokio::net::TcpListener;
use tokio::task::JoinSet;

/// The most that a request can have before its body. Chrome keeps up to 180 cookies of 4 KB
/// for one address, and other browsers less.
const LARGEST_HEAD: usize = 2 * 1024 * 1024;

/// How long to wait if the system has no more connections.
const PAUSE: Duration = Duration::from_millis(200);

pub async fn serve(listener: TcpListener, router: Router) -> io::Result<()> {
    // They end with this, so that nobody goes on with a program that has made room for another.
    let mut connections = JoinSet::new();
    loop {
        while connections.try_join_next().is_some() {}
        let stream = match listener.accept().await {
            Ok((stream, _)) => stream,
            Err(_) => {
                tokio::time::sleep(PAUSE).await;
                continue;
            }
        };
        let service = TowerToHyperService::new(router.clone());
        connections.spawn(async move {
            let mut server = http1::Builder::new();
            server.max_buf_size(LARGEST_HEAD);
            // It only fails if the browser goes away.
            let _ = server.serve_connection(TokioIo::new(stream), service).await;
        });
    }
}
