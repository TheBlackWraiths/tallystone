# Changes to tiny_http 0.12.0

The latest release has bugs that let anyone who can reach a server stop it, without
signing in. They can't be worked around from outside the library.

- `util/equal_reader.rs`: a request body nobody read was discarded through a buffer as
  large as the client *claimed* it was, so one request with a huge `Content-Length`
  aborted the process. It now uses a small fixed buffer.
- `lib.rs`: sockets get read and write timeouts (`SOCKET_TIMEOUT`), so stalled clients
  don't hold threads forever.
- `util/refined_tcp_stream.rs`: after a read fails, the connection reads as closed. The
  rest of a timed-out body must never be taken for the next request.
- `util/paced_reader.rs`, `request.rs`, `client.rs`: a body that arrives slower than 1 KB/s
  on average (after 30 seconds), or misses the deadline set with the new
  `Request::set_body_deadline`, ends the connection.
- `request.rs`: `Connection: upgrade` is ignored. It made the body endless, and upgrades
  aren't used here.
- `lib.rs`: a failed `accept` (a client that hung up early, too many open files) no
  longer ends the accept loop.
- `client.rs`: request lines and headers have size limits, and a client that is gone
  before its address is read no longer causes a panic.
- `lib.rs`: at most `MAX_CONNECTIONS` (1024) connections are served at once, each on
  its own thread. Further connections are closed as soon as they're accepted, so
  opening many idle connections can't use up the machine's threads or memory.

If a release fixes these, go back to the version from crates.io.
