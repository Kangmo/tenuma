# strace -yy labels the socket and the returned memfd. Sum successful
# transfers so a short read of the length prefix is harmless.
/^recvmsg\(.*UNIX-STREAM:.*SCM_RIGHTS.*MSG_CMSG_CLOEXEC.* = 1$/ { offers++; next }
/^mmap\(.*PROT_READ, MAP_SHARED, .*memfd:oracle-reply.* = 0x/ { mappings++; next }
/^(recvfrom|read|readv|recvmsg|recvmmsg|splice)\(.*<UNIX-STREAM:/ && $NF ~ /^[0-9]+$/ {
    if ($0 ~ /^recvmmsg\(/) unsupported = 1
    bytes += $NF
    calls++
}
END {
    header = 8
    # The CLI appends one newline after each complete batch.
    payload = output - 1
    shared = (mode == "mapped")
    expected = header + (shared ? 0 : payload)
    if (unsupported || payload < 65536 || bytes != expected ||
        offers != shared || mappings != shared) {
        printf "Invalid %s reply: offers=%d maps=%d bytes=%d expected=%d\n", \
            mode, offers, mappings, bytes, expected > "/dev/stderr"
        exit 1
    }
    printf "PASS %s %s payload=%d socket_bytes=%d reads=%d maps=%d\n", \
        mode, stage, payload, bytes, calls, mappings
}
