/* BB10.3.3 ARM libc layout probe. Compiled by bb10-cc against NDK 10.3.1. */

#include <limits.h>
#include <stddef.h>
#include <stdint.h>
#include <time.h>
#include <sys/stat.h>
#include <dirent.h>
#include <ucontext.h>
#include <setjmp.h>
#include <sys/syspage.h>
#include <pthread.h>
#include <errno.h>
#include <wchar.h>
#include <sys/socket.h>
#include <sys/platform.h>
#include <arm/platform.h>
#include <fcntl.h>
#include <unistd.h>
#include <signal.h>
#include <poll.h>
#include <netdb.h>
#include <sys/types.h>
#include <sys/wait.h>
#include <sys/uio.h>
#include <sys/un.h>
#include <sys/time.h>
#include <sys/utsname.h>
#include <netinet/in.h>
#include <netinet/tcp.h>

#define ASSERT_EQ(name, a, b) typedef char assert_##name[(a) == (b) ? 1 : -1]

ASSERT_EQ(char_unsigned, CHAR_MIN, 0);
ASSERT_EQ(sizeof_char, sizeof(char), 1);
ASSERT_EQ(sizeof_long, sizeof(long), 4);
ASSERT_EQ(sizeof_wchar, sizeof(wchar_t), 4);
ASSERT_EQ(wchar_unsigned, (wchar_t)-1 > 0, 1);
ASSERT_EQ(sizeof_time, sizeof(time_t), 4);
ASSERT_EQ(sizeof_off, sizeof(off_t), 4);
ASSERT_EQ(sizeof_ino, sizeof(ino_t), 4);
ASSERT_EQ(sizeof_pthread, sizeof(pthread_t), 4);
ASSERT_EQ(sizeof_timespec, sizeof(struct timespec), 8);
ASSERT_EQ(off_tv_sec, offsetof(struct timespec, tv_sec), 0);
ASSERT_EQ(off_tv_nsec, offsetof(struct timespec, tv_nsec), 4);

ASSERT_EQ(sizeof_stat, sizeof(struct stat), 72);
ASSERT_EQ(off_st_ino, offsetof(struct stat, st_ino), 0);
ASSERT_EQ(off_st_size, offsetof(struct stat, st_size), 8);
ASSERT_EQ(off_st_mtime, offsetof(struct stat, st_mtime), 32);
ASSERT_EQ(off_st_atime, offsetof(struct stat, st_atime), 36);
ASSERT_EQ(off_st_ctime, offsetof(struct stat, st_ctime), 40);
ASSERT_EQ(off_st_mode, offsetof(struct stat, st_mode), 44);
ASSERT_EQ(sizeof_st_mtime, sizeof(((struct stat *)0)->st_mtime), 4);

ASSERT_EQ(sizeof_dirent, sizeof(struct dirent), 24);
ASSERT_EQ(off_d_ino, offsetof(struct dirent, d_ino), 0);
ASSERT_EQ(off_d_offset, offsetof(struct dirent, d_offset), 8);
ASSERT_EQ(off_d_name, offsetof(struct dirent, d_name), 20);

ASSERT_EQ(sizeof_cpu, sizeof(ARM_CPU_REGISTERS), 68);
ASSERT_EQ(sizeof_fpu, sizeof(ARM_FPU_REGISTERS), 272);
ASSERT_EQ(sizeof_mcontext, sizeof(mcontext_t), 344);
ASSERT_EQ(align_mcontext, _Alignof(mcontext_t), 8);
ASSERT_EQ(off_mc_cpu, offsetof(mcontext_t, cpu), 0);
ASSERT_EQ(off_mc_fpu, offsetof(mcontext_t, fpu), 72);

ASSERT_EQ(sizeof_stack, sizeof(stack_t), 12);
ASSERT_EQ(sizeof_ucontext, sizeof(ucontext_t), 368);
ASSERT_EQ(off_uc_mcontext, offsetof(ucontext_t, uc_mcontext), 24);

ASSERT_EQ(jmpbufsize, __JMPBUFSIZE, 64);
ASSERT_EQ(sizeof_jmpbuf, sizeof(jmp_buf), 272);
ASSERT_EQ(align_jmpbuf, _Alignof(jmp_buf), 8);

ASSERT_EQ(eagain, EAGAIN, 11);
ASSERT_EQ(einval, EINVAL, 22);
ASSERT_EQ(enotsup, ENOTSUP, 48);

#ifdef SOCK_CLOEXEC
#error "SOCK_CLOEXEC must not be defined in BB10 sys/socket.h"
#endif

/* pthread, signal, socket and constant layout. Values measured from NDK 10.3.1 headers.
 * scripts/check-libc-crosscheck.sh compares the same items against the patched Rust libc. */
ASSERT_EQ(sizeof_pthread_attr_t, sizeof(pthread_attr_t), 76);
ASSERT_EQ(align_pthread_attr_t, _Alignof(pthread_attr_t), 4);
ASSERT_EQ(sizeof_pthread_mutex_t, sizeof(pthread_mutex_t), 8);
ASSERT_EQ(align_pthread_mutex_t, _Alignof(pthread_mutex_t), 4);
ASSERT_EQ(sizeof_pthread_mutexattr_t, sizeof(pthread_mutexattr_t), 32);
ASSERT_EQ(sizeof_pthread_cond_t, sizeof(pthread_cond_t), 8);
ASSERT_EQ(align_pthread_cond_t, _Alignof(pthread_cond_t), 4);
ASSERT_EQ(sizeof_pthread_condattr_t, sizeof(pthread_condattr_t), 32);
ASSERT_EQ(sizeof_pthread_rwlock_t, sizeof(pthread_rwlock_t), 48);
ASSERT_EQ(sizeof_pthread_key_t, sizeof(pthread_key_t), 4);
ASSERT_EQ(sizeof_sigset_t, sizeof(sigset_t), 8);
ASSERT_EQ(sizeof_struct_sigaction, sizeof(struct sigaction), 16);
ASSERT_EQ(sizeof_struct_timeval, sizeof(struct timeval), 8);
ASSERT_EQ(sizeof_struct_iovec, sizeof(struct iovec), 8);
ASSERT_EQ(sizeof_struct_pollfd, sizeof(struct pollfd), 8);
ASSERT_EQ(sizeof_socklen_t, sizeof(socklen_t), 4);
ASSERT_EQ(sizeof_sa_family_t, sizeof(sa_family_t), 1);
ASSERT_EQ(sizeof_struct_sockaddr, sizeof(struct sockaddr), 16);
ASSERT_EQ(off_sockaddr_sa_family, offsetof(struct sockaddr, sa_family), 1);
ASSERT_EQ(off_sockaddr_sa_data, offsetof(struct sockaddr, sa_data), 2);
ASSERT_EQ(sizeof_struct_sockaddr_in, sizeof(struct sockaddr_in), 16);
ASSERT_EQ(off_sockaddr_in_sin_family, offsetof(struct sockaddr_in, sin_family), 1);
ASSERT_EQ(off_sockaddr_in_sin_port, offsetof(struct sockaddr_in, sin_port), 2);
ASSERT_EQ(off_sockaddr_in_sin_addr, offsetof(struct sockaddr_in, sin_addr), 4);
ASSERT_EQ(sizeof_struct_sockaddr_in6, sizeof(struct sockaddr_in6), 28);
ASSERT_EQ(off_sockaddr_in6_sin6_port, offsetof(struct sockaddr_in6, sin6_port), 2);
ASSERT_EQ(off_sockaddr_in6_sin6_flowinfo, offsetof(struct sockaddr_in6, sin6_flowinfo), 4);
ASSERT_EQ(off_sockaddr_in6_sin6_addr, offsetof(struct sockaddr_in6, sin6_addr), 8);
ASSERT_EQ(off_sockaddr_in6_sin6_scope_id, offsetof(struct sockaddr_in6, sin6_scope_id), 24);
ASSERT_EQ(sizeof_struct_sockaddr_un, sizeof(struct sockaddr_un), 106);
ASSERT_EQ(off_sockaddr_un_sun_path, offsetof(struct sockaddr_un, sun_path), 2);
ASSERT_EQ(sizeof_struct_sockaddr_storage, sizeof(struct sockaddr_storage), 128);
ASSERT_EQ(align_struct_sockaddr_storage, _Alignof(struct sockaddr_storage), 8);
ASSERT_EQ(sizeof_struct_in6_addr, sizeof(struct in6_addr), 16);
ASSERT_EQ(sizeof_struct_msghdr, sizeof(struct msghdr), 28);
ASSERT_EQ(off_msghdr_msg_iov, offsetof(struct msghdr, msg_iov), 8);
ASSERT_EQ(off_msghdr_msg_control, offsetof(struct msghdr, msg_control), 16);
ASSERT_EQ(off_msghdr_msg_flags, offsetof(struct msghdr, msg_flags), 24);
ASSERT_EQ(sizeof_struct_addrinfo, sizeof(struct addrinfo), 32);
ASSERT_EQ(off_addrinfo_ai_addrlen, offsetof(struct addrinfo, ai_addrlen), 16);
ASSERT_EQ(off_addrinfo_ai_addr, offsetof(struct addrinfo, ai_addr), 24);
ASSERT_EQ(off_addrinfo_ai_canonname, offsetof(struct addrinfo, ai_canonname), 20);
ASSERT_EQ(off_addrinfo_ai_next, offsetof(struct addrinfo, ai_next), 28);
ASSERT_EQ(sizeof_struct_linger, sizeof(struct linger), 8);
ASSERT_EQ(sizeof_struct_utsname, sizeof(struct utsname), 1285);
ASSERT_EQ(k_O_RDONLY, O_RDONLY, 0);
ASSERT_EQ(k_O_WRONLY, O_WRONLY, 1);
ASSERT_EQ(k_O_RDWR, O_RDWR, 2);
ASSERT_EQ(k_O_ACCMODE, O_ACCMODE, 3);
ASSERT_EQ(k_O_APPEND, O_APPEND, 8);
ASSERT_EQ(k_O_CREAT, O_CREAT, 256);
ASSERT_EQ(k_O_TRUNC, O_TRUNC, 512);
ASSERT_EQ(k_O_EXCL, O_EXCL, 1024);
ASSERT_EQ(k_O_NONBLOCK, O_NONBLOCK, 128);
ASSERT_EQ(k_O_NOCTTY, O_NOCTTY, 2048);
ASSERT_EQ(k_O_CLOEXEC, O_CLOEXEC, 8192);
ASSERT_EQ(k_O_SYNC, O_SYNC, 32);
ASSERT_EQ(k_O_DSYNC, O_DSYNC, 16);
ASSERT_EQ(k_O_LARGEFILE, O_LARGEFILE, 32768);
ASSERT_EQ(k_F_DUPFD, F_DUPFD, 0);
ASSERT_EQ(k_F_GETFD, F_GETFD, 1);
ASSERT_EQ(k_F_SETFD, F_SETFD, 2);
ASSERT_EQ(k_F_GETFL, F_GETFL, 3);
ASSERT_EQ(k_F_SETFL, F_SETFL, 4);
ASSERT_EQ(k_F_GETLK, F_GETLK, 14);
ASSERT_EQ(k_F_SETLK, F_SETLK, 6);
ASSERT_EQ(k_F_SETLKW, F_SETLKW, 7);
#ifdef F_DUPFD_CLOEXEC
#error "F_DUPFD_CLOEXEC must not be defined in BB10 headers"
#endif
ASSERT_EQ(k_FD_CLOEXEC, FD_CLOEXEC, 1);
ASSERT_EQ(k_AF_UNSPEC, AF_UNSPEC, 0);
ASSERT_EQ(k_AF_UNIX, AF_UNIX, 1);
ASSERT_EQ(k_AF_INET, AF_INET, 2);
ASSERT_EQ(k_AF_INET6, AF_INET6, 24);
ASSERT_EQ(k_SOCK_STREAM, SOCK_STREAM, 1);
ASSERT_EQ(k_SOCK_DGRAM, SOCK_DGRAM, 2);
ASSERT_EQ(k_SOCK_RAW, SOCK_RAW, 3);
ASSERT_EQ(k_SOCK_SEQPACKET, SOCK_SEQPACKET, 5);
ASSERT_EQ(k_SOL_SOCKET, SOL_SOCKET, 65535);
ASSERT_EQ(k_SO_REUSEADDR, SO_REUSEADDR, 4);
ASSERT_EQ(k_SO_KEEPALIVE, SO_KEEPALIVE, 8);
ASSERT_EQ(k_SO_BROADCAST, SO_BROADCAST, 32);
ASSERT_EQ(k_SO_ERROR, SO_ERROR, 4103);
ASSERT_EQ(k_SO_RCVTIMEO, SO_RCVTIMEO, 4102);
ASSERT_EQ(k_SO_SNDTIMEO, SO_SNDTIMEO, 4101);
ASSERT_EQ(k_SO_LINGER, SO_LINGER, 128);
ASSERT_EQ(k_SO_TYPE, SO_TYPE, 4104);
ASSERT_EQ(k_SO_RCVBUF, SO_RCVBUF, 4098);
ASSERT_EQ(k_SO_SNDBUF, SO_SNDBUF, 4097);
ASSERT_EQ(k_IPPROTO_TCP, IPPROTO_TCP, 6);
ASSERT_EQ(k_IPPROTO_IP, IPPROTO_IP, 0);
ASSERT_EQ(k_IPPROTO_IPV6, IPPROTO_IPV6, 41);
ASSERT_EQ(k_TCP_NODELAY, TCP_NODELAY, 1);
ASSERT_EQ(k_IP_TTL, IP_TTL, 4);
ASSERT_EQ(k_IPV6_V6ONLY, IPV6_V6ONLY, 27);
ASSERT_EQ(k_MSG_PEEK, MSG_PEEK, 2);
ASSERT_EQ(k_MSG_NOSIGNAL, MSG_NOSIGNAL, 2048);
ASSERT_EQ(k_SHUT_RD, SHUT_RD, 0);
ASSERT_EQ(k_SHUT_WR, SHUT_WR, 1);
ASSERT_EQ(k_SHUT_RDWR, SHUT_RDWR, 2);
ASSERT_EQ(k_EAI_SYSTEM, EAI_SYSTEM, 11);
ASSERT_EQ(k_EINTR, EINTR, 4);
ASSERT_EQ(k_EWOULDBLOCK, EWOULDBLOCK, 11);
ASSERT_EQ(k_ENOSYS, ENOSYS, 89);
ASSERT_EQ(k_EINPROGRESS, EINPROGRESS, 236);
ASSERT_EQ(k_ECONNREFUSED, ECONNREFUSED, 261);
ASSERT_EQ(k_ETIMEDOUT, ETIMEDOUT, 260);
ASSERT_EQ(k_EEXIST, EEXIST, 17);
ASSERT_EQ(k_ENOENT, ENOENT, 2);
ASSERT_EQ(k_PTHREAD_STACK_MIN, PTHREAD_STACK_MIN, 256);
ASSERT_EQ(k_PTHREAD_CREATE_JOINABLE, PTHREAD_CREATE_JOINABLE, 0);
ASSERT_EQ(k_PTHREAD_CREATE_DETACHED, PTHREAD_CREATE_DETACHED, 1);
ASSERT_EQ(k_PTHREAD_MUTEX_NORMAL, PTHREAD_MUTEX_NORMAL, 3);
ASSERT_EQ(k_PTHREAD_MUTEX_RECURSIVE, PTHREAD_MUTEX_RECURSIVE, 2);
ASSERT_EQ(k__SC_PAGESIZE, _SC_PAGESIZE, 11);
ASSERT_EQ(k__SC_NPROCESSORS_ONLN, _SC_NPROCESSORS_ONLN, 91);
ASSERT_EQ(k_CLOCK_REALTIME, CLOCK_REALTIME, 0);
ASSERT_EQ(k_CLOCK_MONOTONIC, CLOCK_MONOTONIC, 2);
ASSERT_EQ(k_SIGPIPE, SIGPIPE, 13);
ASSERT_EQ(k_SIGSEGV, SIGSEGV, 11);
ASSERT_EQ(k_SIGBUS, SIGBUS, 10);
ASSERT_EQ(k_SIG_SETMASK, SIG_SETMASK, 2);
ASSERT_EQ(k_SA_SIGINFO, SA_SIGINFO, 2);
#ifdef SA_RESTART
#error "SA_RESTART must not be defined in BB10 headers"
#endif
ASSERT_EQ(k_POLLIN, POLLIN, 5);
ASSERT_EQ(k_POLLOUT, POLLOUT, 2);
ASSERT_EQ(k_POLLHUP, POLLHUP, 64);
ASSERT_EQ(k_POLLERR, POLLERR, 32);
ASSERT_EQ(k_S_IFMT, S_IFMT, 61440);
ASSERT_EQ(k_S_IFDIR, S_IFDIR, 16384);
ASSERT_EQ(k_S_IFREG, S_IFREG, 32768);
ASSERT_EQ(k_S_IFLNK, S_IFLNK, 40960);
#ifdef AT_FDCWD
#error "AT_FDCWD must not be defined in BB10 headers"
#endif
ASSERT_EQ(k_WNOHANG, WNOHANG, 64);

/* ring's BB10 NEON detector (patches/crates/ring-0.17.14.patch, src/cpu/arm/nto.rs)
   reads the system page with these hard-coded offsets. */
ASSERT_EQ(syspage_num_cpu_off, offsetof(struct syspage_entry, num_cpu), 6);
ASSERT_EQ(syspage_cpuinfo_off, offsetof(struct syspage_entry, cpuinfo), 24);
ASSERT_EQ(syspage_entry_info_size, sizeof(syspage_entry_info), 4);
ASSERT_EQ(syspage_entry_info_entry_off, offsetof(syspage_entry_info, entry_off), 0);
ASSERT_EQ(syspage_entry_info_entry_size, offsetof(syspage_entry_info, entry_size), 2);
ASSERT_EQ(cpuinfo_entry_size, sizeof(struct cpuinfo_entry), 32);
ASSERT_EQ(cpuinfo_entry_flags_off, offsetof(struct cpuinfo_entry, flags), 8);
ASSERT_EQ(arm_cpu_flag_neon, ARM_CPU_FLAG_NEON, 0x40);

int libc_layout_probe(void) {
    return (int)sizeof(struct stat) + (CHAR_MIN == 0) + (EAGAIN == 11);
}
