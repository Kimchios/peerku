# syntax=docker/dockerfile:1.7
# Builds the Erlang/OTP gateway release. Bases pinned by digest; Dependabot bumps them.
#   docker build -f infra/docker/gateway.Dockerfile .
FROM docker.io/library/erlang:29@sha256:f495329a673a3d1a29b34f086afc71eb0188d32d0b4603af735a734206039616 AS build
WORKDIR /src
COPY proto ./proto
COPY services/gateway ./services/gateway
WORKDIR /src/services/gateway
RUN rebar3 as prod tar \
    && mkdir -p /out && tar -xzf _build/prod/rel/gateway/gateway-*.tar.gz -C /out

FROM docker.io/library/erlang:29-slim@sha256:548fb8fa9e0d627a1c58e398e949d68c46465f766ee5eac3ea406a861764f072
RUN useradd --system --uid 10001 --user-group peerku \
    && install -d -o 10001 -g 10001 -m 0770 /run/peerku
COPY --from=build --chown=10001:10001 /out /opt/gateway
USER 10001
EXPOSE 7443 9100
HEALTHCHECK --interval=10s --timeout=3s --retries=5 CMD ["/opt/gateway/bin/gateway", "ping"]
CMD ["/opt/gateway/bin/gateway", "foreground"]
