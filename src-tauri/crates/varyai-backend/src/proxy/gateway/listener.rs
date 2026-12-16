use std::{io, net::SocketAddr};
use tokio::net::TcpListener;

pub(super) async fn bind(addr: SocketAddr) -> io::Result<TcpListener> {
    #[cfg(windows)]
    {
        // TcpSocket creates a non-inheritable Winsock handle before bind. Clearing
        // inheritance after binding would race concurrent helper launches.
        let socket = if addr.is_ipv4() {
            tokio::net::TcpSocket::new_v4()?
        } else {
            tokio::net::TcpSocket::new_v6()?
        };
        socket.bind(addr)?;
        // Match Mio's Windows listener backlog; do not enable SO_REUSEADDR.
        socket.listen(128)
    }
    #[cfg(not(windows))]
    TcpListener::bind(addr).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn gateway_listener_is_private_to_the_process() -> io::Result<()> {
        let listener = bind(([127, 0, 0, 1], 0).into()).await?;
        #[cfg(windows)]
        {
            use std::os::windows::io::AsRawSocket;
            use windows_sys::Win32::Foundation::{GetHandleInformation, HANDLE_FLAG_INHERIT};
            let mut flags = 0;
            // The listener owns this live socket for the duration of the call.
            if unsafe { GetHandleInformation(listener.as_raw_socket() as _, &mut flags) } == 0 {
                return Err(io::Error::last_os_error());
            }
            assert_eq!(flags & HANDLE_FLAG_INHERIT, 0);
        }
        #[cfg(unix)]
        {
            use std::os::fd::AsRawFd;
            // F_GETFD only reads flags from the live descriptor.
            let flags = unsafe { libc::fcntl(listener.as_raw_fd(), libc::F_GETFD) };
            if flags == -1 {
                return Err(io::Error::last_os_error());
            }
            assert_ne!(flags & libc::FD_CLOEXEC, 0);
        }
        let address = listener.local_addr()?;
        assert!(bind(address).await.is_err());
        drop(listener);
        let _replacement = bind(address).await?;
        Ok(())
    }
}
