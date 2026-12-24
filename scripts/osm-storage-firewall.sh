#!/bin/sh
# Block external access to raw Logos Storage APIs (docker-published
# 8080/8081/8083/8084, full read/write/debug). Localhost allowed so
# tools and the read-only proxy on 8082 keep working. Docker DNAT
# bypasses ufw INPUT, so filter in DOCKER-USER on original dst port.
# Temporary host: VPS expires 2026-12-29.
for p in 8080 8081 8083 8084; do
  iptables -C DOCKER-USER -p tcp ! -s 127.0.0.1/32 -m conntrack --ctorigdstport $p -j DROP 2>/dev/null || iptables -A DOCKER-USER -p tcp ! -s 127.0.0.1/32 -m conntrack --ctorigdstport $p -j DROP
  ip6tables -C DOCKER-USER -p tcp ! -s ::1/128 -m conntrack --ctorigdstport $p -j DROP 2>/dev/null || ip6tables -A DOCKER-USER -p tcp ! -s ::1/128 -m conntrack --ctorigdstport $p -j DROP || true
done
