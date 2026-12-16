# Tallystone community server
# Build:  docker build -t tallystone-server ./server
# Run:    docker run -d -p 7420:7420 -v tallystone-data:/data --name tallystone tallystone-server
FROM rust:1-slim AS build
WORKDIR /src
COPY Cargo.toml Cargo.lock* ./
COPY vendor ./vendor
COPY src ./src
RUN cargo build --release

FROM debian:bookworm-slim
COPY --from=build /src/target/release/tallystone-server /usr/local/bin/tallystone-server
ENV TALLYSTONE_DATA=/data \
    PORT=7420
VOLUME /data
EXPOSE 7420
CMD ["tallystone-server"]
