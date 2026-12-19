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
# Runs as an ordinary user, not root. A volume made by an older image belongs to root:
# hand it over once with
#   docker run --rm -u 0 -v tallystone-data:/data --entrypoint chown tallystone-server -R 10001:10001 /data
RUN useradd --system --uid 10001 --user-group --no-create-home --home-dir /data tallystone \
    && mkdir -p /data && chown tallystone:tallystone /data
ENV TALLYSTONE_DATA=/data \
    PORT=7420
USER tallystone
VOLUME /data
EXPOSE 7420
CMD ["tallystone-server"]
