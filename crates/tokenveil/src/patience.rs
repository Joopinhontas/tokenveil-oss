//! Closes the connections of clients that do not read what they asked for:
//! they would hold their memory and their place for ever.

use std::future::{ready, Future, Ready};
use std::io::{self, ErrorKind, IoSlice};
use std::pin::Pin;
use std::task::{Context, Poll};
use std::time::Duration;

use axum::http::Request;
use axum_server::accept::Accept;
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::time::{sleep, Instant, Sleep};
use tower_service::Service;
use tv_server::Connection;

/// Time without a single byte taken by a client that is owed some. A slow one
/// takes a few, and starts this again.
pub const STALLED: Duration = Duration::from_secs(60);

/// Accepts connections that end when their client reads nothing for this time,
/// or when a request asks for it through its [`Connection`].
#[derive(Clone, Copy)]
pub struct Patience(pub Duration);

impl<I, S> Accept<I, S> for Patience {
    type Stream = Watched<I>;
    type Service = Carried<S>;
    type Future = Ready<io::Result<(Self::Stream, Self::Service)>>;

    fn accept(&self, stream: I, service: S) -> Self::Future {
        let connection = Connection::default();
        let stream = Watched {
            stream,
            connection: connection.clone(),
            patience: self.0,
            waiting: None,
        };
        ready(Ok((
            stream,
            Carried {
                service,
                connection,
            },
        )))
    }
}

/// Gives each request the connection that carries it.
#[derive(Clone)]
pub struct Carried<S> {
    service: S,
    connection: Connection,
}

impl<S: Service<Request<B>>, B> Service<Request<B>> for Carried<S> {
    type Response = S::Response;
    type Error = S::Error;
    type Future = S::Future;

    fn poll_ready(&mut self, context: &mut Context<'_>) -> Poll<Result<(), S::Error>> {
        self.service.poll_ready(context)
    }

    fn call(&mut self, mut request: Request<B>) -> S::Future {
        request.extensions_mut().insert(self.connection.clone());
        self.service.call(request)
    }
}

pub struct Watched<I> {
    stream: I,
    connection: Connection,
    patience: Duration,
    /// Since when nothing could be written.
    waiting: Option<Pin<Box<Sleep>>>,
}

impl<I: Unpin> Watched<I> {
    fn closed(&self, context: &Context<'_>) -> Option<io::Error> {
        let cut = self.connection.poll_cut(context).is_ready();
        cut.then(|| io::Error::new(ErrorKind::ConnectionAborted, "closed by the server"))
    }

    fn write<T>(
        &mut self,
        context: &mut Context<'_>,
        write: impl FnOnce(Pin<&mut I>, &mut Context<'_>) -> Poll<io::Result<T>>,
    ) -> Poll<io::Result<T>> {
        if let Some(error) = self.closed(context) {
            return Poll::Ready(Err(error));
        }
        if let Poll::Ready(written) = write(Pin::new(&mut self.stream), context) {
            self.waiting = None;
            return Poll::Ready(written);
        }
        let patience = self.patience;
        let waiting = self
            .waiting
            .get_or_insert_with(|| Box::pin(sleep(patience)));
        if waiting.deadline() <= Instant::now() || waiting.as_mut().poll(context).is_ready() {
            let error = "the client does not read what it asked for";
            return Poll::Ready(Err(io::Error::new(ErrorKind::TimedOut, error)));
        }
        Poll::Pending
    }
}

impl<I: AsyncRead + Unpin> AsyncRead for Watched<I> {
    fn poll_read(
        mut self: Pin<&mut Self>,
        context: &mut Context<'_>,
        buffer: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        if let Some(error) = self.closed(context) {
            return Poll::Ready(Err(error));
        }
        Pin::new(&mut self.stream).poll_read(context, buffer)
    }
}

impl<I: AsyncWrite + Unpin> AsyncWrite for Watched<I> {
    fn poll_write(
        mut self: Pin<&mut Self>,
        context: &mut Context<'_>,
        bytes: &[u8],
    ) -> Poll<io::Result<usize>> {
        self.write(context, |stream, context| stream.poll_write(context, bytes))
    }

    fn poll_write_vectored(
        mut self: Pin<&mut Self>,
        context: &mut Context<'_>,
        parts: &[IoSlice<'_>],
    ) -> Poll<io::Result<usize>> {
        self.write(context, |stream, context| {
            stream.poll_write_vectored(context, parts)
        })
    }

    fn is_write_vectored(&self) -> bool {
        self.stream.is_write_vectored()
    }

    fn poll_flush(mut self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<io::Result<()>> {
        self.write(context, |stream, context| stream.poll_flush(context))
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<io::Result<()>> {
        self.write(context, |stream, context| stream.poll_shutdown(context))
    }
}

#[cfg(test)]
mod tests {
    use std::convert::Infallible;
    use std::net::SocketAddr;

    use axum::body::{Body, Bytes};
    use axum::routing::get;
    use axum::{Extension, Router};
    use futures_util::stream;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpStream;
    use tokio::time::timeout;

    use super::*;

    async fn server(patience: Duration) -> SocketAddr {
        let endless = || async {
            let piece = Bytes::from(vec![b'x'; 64 * 1024]);
            Body::from_stream(stream::repeat_with(move || {
                Ok::<_, Infallible>(piece.clone())
            }))
        };
        let cut = |Extension(connection): Extension<Connection>| async move {
            connection.cut();
            "never read"
        };
        let router = Router::new()
            .route("/endless", get(endless))
            .route("/hello", get(|| async { "hello" }))
            .route("/cut", get(cut));
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let address = listener.local_addr().unwrap();
        let server = axum_server::from_tcp(listener).unwrap();
        let server = server.acceptor(Patience(patience));
        let service = router.into_make_service_with_connect_info::<SocketAddr>();
        tokio::spawn(server.serve(service));
        address
    }

    async fn ask(address: SocketAddr, path: &str) -> TcpStream {
        let mut client = TcpStream::connect(address).await.unwrap();
        let request = format!("GET {path} HTTP/1.1\r\nhost: here\r\n\r\n");
        client.write_all(request.as_bytes()).await.unwrap();
        client
    }

    /// Reads until the server closes. Returns how much came.
    async fn drained(mut client: TcpStream) -> usize {
        let mut buffer = vec![0; 1 << 20];
        let mut total = 0;
        loop {
            match client.read(&mut buffer).await {
                Ok(0) | Err(_) => return total,
                Ok(read) => total += read,
            }
        }
    }

    #[tokio::test]
    async fn a_client_that_reads_nothing_is_disconnected() {
        let address = server(Duration::from_millis(400)).await;
        let client = ask(address, "/endless").await;
        tokio::time::sleep(Duration::from_secs(2)).await;
        // What the system held, then the end: a live stream never ends.
        let ended = timeout(Duration::from_secs(10), drained(client)).await;
        assert!(ended.is_ok(), "the connection is still open");
    }

    #[tokio::test]
    async fn a_slow_client_and_a_quiet_one_stay() {
        let address = server(Duration::from_millis(400)).await;
        let mut quiet = ask(address, "/hello").await;
        let mut slow = ask(address, "/endless").await;
        let mut buffer = vec![0; 4 << 20];
        for _ in 0..8 {
            tokio::time::sleep(Duration::from_millis(150)).await;
            let mut read = 0;
            while read < buffer.len() {
                read += slow.read(&mut buffer[read..]).await.unwrap();
            }
        }
        let asked = b"GET /hello HTTP/1.1\r\nhost: here\r\nconnection: close\r\n\r\n";
        quiet.write_all(asked).await.unwrap();
        let mut answers = String::new();
        quiet.read_to_string(&mut answers).await.unwrap();
        assert_eq!(answers.matches("hello").count(), 2, "{answers}");
    }

    #[tokio::test]
    async fn a_request_can_close_its_connection() {
        let address = server(Duration::from_secs(60)).await;
        let client = ask(address, "/cut").await;
        let ended = timeout(Duration::from_secs(5), drained(client)).await;
        assert!(ended.is_ok(), "the connection is still open");
    }
}
