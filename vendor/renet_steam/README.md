# renet_steam 2.1.0, patched

[renet_steam](https://github.com/lucaspoffo/renet) by Lucas Poffo, which carries a session
over Steam. The `Cargo.toml` of this workspace takes it from this folder, and not the released
one. So a game with a workspace of its own gets it with the engine and needs no line for it. It
is without its example, and with these changes:

- `SteamServerTransport` keeps why a client is gone (`take_end_reason`), which Steam tells and
  2.1.0 drops. So the host's log can say whether a player left or was lost.
- Both transports tell when they last heard of the other side
  (`time_since_last_received_packet`), as those of renet_netcode do, and how Steam rates the
  connection (`realtime_status`).
- `SteamServerTransport::take_refusals` tells why it let somebody not in.
- `SteamClientTransport::disconnect_reason` is `None` when Steam gave no reason, and not the
  one of a side that left.
- A client whose game crashed can connect again before the server knows that it was gone. It
  gets a new connection, where 2.1.0 goes on with the state of the old one, and needs no
  free place.
- No Steam id is logged, as players send their logs around.

Once a release has the first of these, delete this folder and name that release in the
`Cargo.toml`.
