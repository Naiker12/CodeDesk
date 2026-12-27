# syntax=docker/dockerfile:1
FROM rust:1.98-slim AS builder
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY crates/domain ./crates/domain
COPY crates/infra-crypto ./crates/infra-crypto
COPY apps/rendezvous ./apps/rendezvous
# Build only the standalone rendezvous binary (no desktop/GUI deps).
RUN sed -i 's/members = .*/members = ["crates\/domain", "crates\/infra-crypto", "apps\/rendezvous"]/; s/default-members = .*/default-members = ["crates\/domain", "apps\/rendezvous"]/' Cargo.toml \
 && cargo build --release -p codedesk-rendezvous

FROM debian:bookworm-slim
RUN useradd --system --uid 10001 --create-home codedesk
RUN mkdir /data && chown codedesk:codedesk /data
COPY --from=builder /src/target/release/codedesk-rendezvous /usr/local/bin/codedesk-rendezvous
USER codedesk
EXPOSE 21116
ENTRYPOINT ["/usr/local/bin/codedesk-rendezvous", "--bind", "0.0.0.0:21116"]
