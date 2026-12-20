# Items compared by scripts/check-libc-crosscheck.sh: (name, C expression, Rust expression).
# MISSING (-999999) marks a constant the headers or the Rust libc do not define.
# The headers side uses #ifdef. The Rust side is detected by scripts/check-libc-crosscheck.sh
# from rustc "cannot find value" errors, so no hand-written list is needed.
# (name, C expression, Rust expression)
S = lambda t, r=None: ("sizeof_"+t.replace(" ","_"), f"sizeof({t})", f"size_of::<libc::{r or t.split()[-1]}>()")
A = lambda t, r=None: ("align_"+t.replace(" ","_"), f"_Alignof({t})", f"align_of::<libc::{r or t.split()[-1]}>()")
O = lambda t, f, r=None: (f"off_{t.split()[-1]}_{f}", f"offsetof({t}, {f})", f"offset_of!(libc::{r or t.split()[-1]}, {f})")
K = lambda c: (c, c, f"libc::{c}")
ITEMS = [
 S("pthread_attr_t"), A("pthread_attr_t"),
 S("pthread_mutex_t"), A("pthread_mutex_t"),
 S("pthread_mutexattr_t"),
 S("pthread_cond_t"), A("pthread_cond_t"),
 S("pthread_condattr_t"),
 S("pthread_rwlock_t"),
 S("pthread_key_t"),
 S("sigset_t"),
 S("struct sigaction", "sigaction"),
 S("struct timeval", "timeval"),
 S("struct iovec", "iovec"),
 S("struct pollfd", "pollfd"),
 S("socklen_t"), S("sa_family_t"),
 S("struct sockaddr", "sockaddr"), O("struct sockaddr", "sa_family"), O("struct sockaddr", "sa_data"),
 S("struct sockaddr_in", "sockaddr_in"), O("struct sockaddr_in","sin_family"), O("struct sockaddr_in","sin_port"), O("struct sockaddr_in","sin_addr"),
 S("struct sockaddr_in6", "sockaddr_in6"), O("struct sockaddr_in6","sin6_port"), O("struct sockaddr_in6","sin6_flowinfo"), O("struct sockaddr_in6","sin6_addr"), O("struct sockaddr_in6","sin6_scope_id"),
 S("struct sockaddr_un", "sockaddr_un"), O("struct sockaddr_un","sun_path"),
 S("struct sockaddr_storage", "sockaddr_storage"), A("struct sockaddr_storage", "sockaddr_storage"),
 S("struct in6_addr", "in6_addr"),
 S("struct msghdr", "msghdr"), O("struct msghdr","msg_iov"), O("struct msghdr","msg_control"), O("struct msghdr","msg_flags"),
 S("struct addrinfo", "addrinfo"), O("struct addrinfo","ai_addrlen"), O("struct addrinfo","ai_addr"), O("struct addrinfo","ai_canonname"), O("struct addrinfo","ai_next"),
 S("struct linger", "linger"),
 S("struct utsname", "utsname"),
 S("nfds_t"),
] + [K(c) for c in """O_RDONLY O_WRONLY O_RDWR O_ACCMODE O_APPEND O_CREAT O_TRUNC O_EXCL O_NONBLOCK O_NOCTTY O_CLOEXEC O_SYNC O_DSYNC O_LARGEFILE
F_DUPFD F_GETFD F_SETFD F_GETFL F_SETFL F_GETLK F_SETLK F_SETLKW F_DUPFD_CLOEXEC FD_CLOEXEC
AF_UNSPEC AF_UNIX AF_INET AF_INET6 SOCK_STREAM SOCK_DGRAM SOCK_RAW SOCK_SEQPACKET SOL_SOCKET
SO_REUSEADDR SO_KEEPALIVE SO_BROADCAST SO_ERROR SO_RCVTIMEO SO_SNDTIMEO SO_LINGER SO_TYPE SO_RCVBUF SO_SNDBUF
IPPROTO_TCP IPPROTO_IP IPPROTO_IPV6 TCP_NODELAY IP_TTL IPV6_V6ONLY MSG_PEEK MSG_NOSIGNAL SHUT_RD SHUT_WR SHUT_RDWR
EAI_SYSTEM EINTR EAGAIN EWOULDBLOCK ENOSYS EINPROGRESS ECONNREFUSED ETIMEDOUT EEXIST ENOENT
PTHREAD_STACK_MIN PTHREAD_CREATE_JOINABLE PTHREAD_CREATE_DETACHED PTHREAD_MUTEX_NORMAL PTHREAD_MUTEX_RECURSIVE
_SC_PAGESIZE _SC_NPROCESSORS_ONLN CLOCK_REALTIME CLOCK_MONOTONIC
SIGPIPE SIGSEGV SIGBUS SIG_SETMASK SA_SIGINFO SA_RESTART POLLIN POLLOUT POLLHUP POLLERR
POLLPRI POLLRDNORM POLLRDBAND POLLWRNORM POLLWRBAND POLLNVAL POLLRDHUP
S_IFMT S_IFDIR S_IFREG S_IFLNK AT_FDCWD WNOHANG""".split()]
