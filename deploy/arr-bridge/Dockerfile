# deplex-arr-bridge: nginx with the bridge configuration baked in (no bind mounts needed in Portainer).
ARG BASE=nginxinc/nginx-unprivileged:1.29-alpine
FROM ${BASE}
COPY --chmod=0644 nginx.conf /etc/nginx/nginx.conf
COPY --chmod=0644 bridge_proxy.conf /etc/nginx/bridge_proxy.conf
COPY --chmod=0644 sonarr_proxy.conf sonarr_avain.conf /etc/nginx/
EXPOSE 8096 8989
HEALTHCHECK --interval=60s --timeout=5s --retries=3 CMD wget -q -O /dev/null http://127.0.0.1:8096/bridge-health || exit 1
