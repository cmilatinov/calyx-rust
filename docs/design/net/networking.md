# Networking

Multiplayer runs on Renet with the server as the only relay. Network objects
carry ids from per-peer ranges, the server checks every change against
ownership and the ranges, and a client joining mid-session gets a join
snapshot of the replicated state.

Code: `crates/calyx_scene/src/net/` (`network.rs`, `replication.rs`,
`game_message.rs`, `server.rs`, `client.rs`, `message.rs`, `ids.rs`,
`snapshot.rs`, `sync.rs`, `outgoing_syncs.rs`, `playback.rs`, `link.rs`, `ending.rs`,
`steam.rs`, and the network components in `component/`). The lobby calls are in
`crates/calyx_scene/src/steam.rs`, and `vendor/renet_steam` is a patched copy of that crate
(its `README.md` lists the changes).

## Model

- Client/server, with `NetworkObjectId` ownership, the `GameMessage` enum, the
  `MessageHandler` trait and a tick-rate accumulator.
- `Network`'s client, server, queue and local id are private to the `net`
  module. Games host, connect and read the local id through its methods.
- `Network::update_scene` runs the replication handlers in `replication.rs`
  in one pass over the queue. Each handler takes a named context struct: the
  scene handlers take a `ReplicationContext` holding the client, server,
  local id, host id, game message inbox, scene, network object index and
  registries.
- The server is the only relay: clients send to the host, which applies
  spawns, destroys, ownership transfers and component syncs as a peer.
- It forwards spawns, destroys, component enabled-state changes
  (`SetComponentEnabled`, sent by `Network::set_component_enabled`) and syncs to
  every other client, and an accepted transfer to every client, its sender
  included.
- A transfer, destroy, enabled-state change or sync from a client that does
  not own the object is dropped.
- `Network` finds an object by id through its `NetworkObjectIndex`
  (`object_index.rs`). The scene knows nothing of network ids: before each
  lookup the index reads the scene's change journal and updates the objects
  whose `ComponentNetworkObject` changed or that left the scene. When the
  journal no longer holds every change since its last read, it scans the
  scene instead.

## Synchronized components

`ComponentNetworkTransform` and `ComponentNetworkAnimator` send their value while this
peer owns the object, and show what its owner sent otherwise.

- The latest value of each component leaves with the network tick, whatever the frame
  rate is (`outgoing_syncs.rs`). Those of one moment travel together in a `SyncGroup`
  that fits into a packet, and the receiver takes it apart again.
- A value that stays the same leaves only every half second, in case the last change was
  lost. A transform counts as the same until it is off by half a millimetre, since physics
  changes the last digits of what it holds in place.
- A trigger of an animator is gone once its transition begins, which is mostly before the
  next tick. It stays in the value until a tick has sent it, and sets off one transition on
  each peer.
- A tick carries 60 000 bytes. The reliable channels are served first, so syncs beyond
  that never hold up what must arrive.
- A sync carries its owner's own clock (`Time::static_time`), which `SyncTime` never
  sets. The receiver measures how far behind its clock the syncs arrive that take
  the least time, and shows the value three network ticks behind those
  (`playback.rs`). So the motion is even at any latency, and right after a peer
  joined. Only syncs that take over 30 ms longer than the fastest of the last one to
  two seconds make it uneven.
- A sync that comes over a quarter of a second later than that is only late, and nothing
  jumps. Once three in a row do, that is how long they take now, and the playback is timed
  anew (`ComponentNetworkTransform::restarts` counts it).
- When the object gets another owner, it stays where it is until the first sync of
  that one.
- Until the playback reaches the first sync, that one shows.
- `Network::instantiate_prefab_at` spawns a prefab in a place, on every peer from
  the first frame. `instantiate_prefab` leaves it where the prefab has it until the
  first sync.
- When a peer shows something wrongly, a game can repair it. `Network::spawn_again` sends a
  peer the entry of the join snapshot for one object, which a peer that has it ignores.
  `ComponentNetworkTransform::start_anew` forgets where the owner said the object is.

## Game messages

A game sends its own typed messages through `game_message.rs`. Its message
types implement `NetMessage`, which requires `TypeUuid`, serde's
`Serialize` and `DeserializeOwned`, `Send` and `'static`, and names each
value's `Relay`:

| Relay | Sender | Delivered to |
| --- | --- | --- |
| `ToAll` (the default) | host only | every client |
| `ToHost` | any peer | the host only (a host sending it gets it itself) |
| `ToPeer(id)` | host only | that peer only |
| `ToOwnerOf(object)` | the object's owner only | every other peer, the host included |

- `Network::send(msg)` routes by `msg.relay()`. `Network::send_via(relay,
  msg)` overrides the route, as when the host replies to the one peer that
  asked. Both return `false` before the peer hosts or joined a session.
- On the wire a message is one engine `GameMessage::Custom` carrying the
  sender, a `RelayTarget` (the relay with the object as its network id), the
  type's UUID and the bincode payload, on the reliable ordered channel
  unless `NetMessage::channel` names another.
  `Network` stays non-generic: the editor holds it across the project
  assembly boundary without knowing the game's types.
- Sends wait in an outbox until the next `Network::update_scene`, which has
  the scene to resolve a `ToOwnerOf` object in. The sender refuses a
  `ToOwnerOf` object it does not own or that has no `ComponentNetworkObject`.
- The server checks each message in the same queue pass as the replication
  messages, so a message about a just-spawned object follows its spawn. It
  refuses a host-only route from a client, a `ToPeer` to a peer that is not
  connected, and a `ToOwnerOf` from a peer that does not own the object (or
  for an object neither its scene nor its `ReplicationRecord` knows), logging
  the sender and type. A refused message reaches no one, and a `ToHost`
  message is never relayed to a client.
- Delivered messages wait in the `Network`'s inbox, across ticks, until
  `Network::receive::<M>()` takes those of type `M`, each with its sender's
  id. Unlike the engine queue they do not expire, since a game may read a
  type only once a screen is ready; past 4096 unread messages the oldest is
  dropped with a warning. Messages of different types are not ordered
  against each other, so a game that needs one order across them declares
  one enum.
- `Network::take_events` returns `NetEvent`s: `PeerConnected` and
  `PeerDisconnected` on the host and on clients, and on a client `Connected`
  (it joined; `local_id` and `host_id` are known) and `Disconnected` (its
  connection was lost or never made), which a host gets too when its
  [Steam lobby](#steam-sessions) could not open. `Network::local_id`, `host_id`,
  `is_host` and `peers` tell a game who it is and who else is in the
  session; clients learn the host's id from `SelfConnected`.
- `PeerDisconnected` and `Disconnected` carry a `Departure`: the peer `Left`, was `Lost`, or
  was `Refused`.
- A game that tells something only when it changes has to tell it again to whoever joins.
  `Network::arrivals` counts them. The number of peers does not show it when one comes as
  another leaves.
- Dropping a `Server` disconnects its clients, and dropping a `Client`
  disconnects it from the server, so both sides report the departure at
  once rather than on a timeout.

## The log of a session

Players send their logs around after a play test, so the logs of all peers can be read
together and say nothing about who somebody is.

- A peer is a number, `Player 2`, which is its [id range](#ids) (`Network::number_of`). No
  Steam id, address or name is logged.
- Both sides write the short number of the session (`Network::session`) and what the host's
  clock reads.
- Each step of joining has a line with the time since it began. A game adds its own with
  `Network::log_join_step`.
- Every ten seconds there is a line about each connection: ping, loss, bytes in and out,
  the time since the peer was heard, and over Steam its quality rating. One that gets
  silent, loses packets or gets slow has a warning at once (`link.rs`). `Network::link` gives
  a game the same numbers.
- When a connection ends, the log says why, with the library's own reason (`ending.rs`). For
  one that was lost, the state of each of the last 30 seconds follows.
- A frame of over a quarter of a second has a warning, since the others hear nothing
  meanwhile.

## The network view

`ComponentNetworkView` shows a player how the connections are, so that somebody who plays a
package can say whether what felt wrong was the network, and whose. It belongs once into a
scene.

- The project's action map binds `show_network`, which opens and closes the view, and
  `mark_moment`. A game can also call `show` and `mark`.
- The table has a row for each other peer with its `LinkState` and how late it is shown.
  What is past a limit of the log is orange and has a `!`. Above it stand the session's number
  and the name of the log file (`logging::log_file`). Once a client has lost the host, it
  says that the connection is over, until the game leaves the session.
- Who left is shown as gone for ten seconds, or until a peer with the same name comes.
- The game gives a peer its name and the object it moves with `introduce`. With `remarks` it
  names a column of its own and fills it with `remark`. The names do not go into the log.
- A client is connected to the host only. While its view is open, the host tells it once a
  second how the other clients are.
- Marking a moment writes these numbers into the player's own log, also while the view is
  closed. The other peers do not hear of it. A game that sees `marks` grow can add what else
  it knows.
- How late a peer is shown is `ComponentNetworkTransform::behind`, the age of its place
  beyond the best travel time, plus half the ping.

## Sockets

- `Network::host` binds the server's UDP socket to the address it is given.
  `0.0.0.0` or `[::]` with a port listens on every interface, and port 0
  takes one the OS chooses (`Server::bound_addr` reports it).
- `Client::connect` binds the unspecified address of the server address's
  family (`0.0.0.0:0` for an IPv4 host, `[::]:0` for IPv6) with a port the
  OS chooses, so a client reaches a host on this machine or on another one.
  The OS picks the source interface for each packet from its routes.
- Authentication is netcode's unsecure mode, which skips the check of the
  address a client dialled against the server's public addresses, so a host
  bound to an unspecified address accepts clients on any of its addresses.
  A host behind NAT needs a forwarded port, or a [Steam session](#steam-sessions).

## Steam sessions

A session runs over UDP or over Steam, never both. Over Steam the players meet
in a Steam lobby, and Steam connects them without an address or a forwarded
port. Everything else in this document works the same. The game needs
[Steam support](../project/standalone-player.md#steam).

```rust
// The host opens a friends-only lobby for four players, itself included.
network.host_steam(&steam, 4)?;
// Once the lobby is open:
if let Some(lobby) = network.lobby() {
    steam.open_invite_dialog(lobby);
}
// Everywhere, once a frame: a friend's invite was accepted or "Join Game" clicked.
if let Some(request) = steam.take_join_request() {
    // The game may first ask the player about joining `request.friend_name`.
    network.join_steam(&mut steam, request.lobby)?;
}
```

- `Steam::online_friends` lists the friends who are online, each with the lobby of
  this game it is in. So a game can offer to join a friend, and `Steam::invite`
  sends one an invite. Both work without Steam's overlay, which `open_invite_dialog`
  needs. `Steam::name_of` gives the name of a peer.
- An accepted invite reaches a game that runs as a `JoinRequest`. Otherwise Steam
  starts the game with `+connect_lobby <id>` on its command line, which the game
  reads itself. With Valve's test ID it starts Valve's test game instead, so there
  the invited friend needs to have the game running.
- `steam` is `Resources::steam`. Without Steam, `host_steam` and `join_steam`
  return an error and `take_join_request` returns nothing, also in an engine
  built without the `steam` feature.
- Steam answers over the following frames. A host hosts at once, and
  `Network::lobby` is `None` until its lobby is open. A guest gets
  `NetEvent::Connected` once it joined. `NetEvent::Disconnected` means that
  the lobby was full or gone, that its host did not answer, or, on a host,
  that Steam could not open the lobby. The log says which.
- A peer's id is its Steam account's id.
- The host accepts only members of its lobby. It also refuses an account that
  is still connected, because Renet would mix up the two connections. This
  happens when a player's game crashed and they are back before the host
  notices the loss, which takes Steam about 10 seconds.
- A guest can reach the host before the host sees it in the lobby, and is then
  refused. So a guest whose connection fails tries again every second, for 15
  seconds. A guest that had joined does not reconnect.
- `Network::leave`, dropping the `Network` and starting another session leave
  the Steam lobby. So does every `NetEvent::Disconnected`. Steam gives a lobby
  whose owner left to another member, so a guest that stayed would keep a
  lobby open that has no host.
- When a session ends before Steam's answer arrives, the answer's callback
  leaves the lobby (`LobbyMembership` in `steam/lobby.rs`).

Tests have no Steam client, so the code that calls Steam
(`net/steam/transport.rs` and `steam.rs`) is checked by hand with two accounts.

## Ids

- Network object ids are `range << 32 | counter`. The server reserves a range
  for each peer as it joins (the host takes the first, range 0 stays with
  objects authored into a scene, and a range is never handed out twice in a
  session) and sends it in `SelfConnected`. A peer that comes back gets a new
  one, also over Steam, where its peer id is the same as before.
- Each peer's `NetworkIdAllocator` counts up within its own range, so honest
  peers never collide.
- The server refuses a client's whole `SpawnPrefab` when an id is outside the
  sender's range, repeats within the spawn or already exists in the scene
  (checked before it instantiates anything), or when the ids do not name
  exactly the prefab's network objects (its instance is then undone). It
  relays nothing it refused and logs the sender and the offending ids.
- A client refuses a relayed spawn whose ids do not name exactly the prefab's
  network objects too, which catches spawns of a prefab the host could not
  load.

## What a peer leaves behind

The objects of a peer that is gone stay in every scene, and in the snapshot for those who
join. `Network::is_left_behind` tells the host which these are. When the peer is back with
the same id, they are what it owned before and was not given since. The host may destroy them with `Network::destroy_game_object`, for
everyone, although it does not own them.

## Join snapshot

A client that joins mid-session gets a snapshot of the replicated state
changed at runtime.

- **Record.** The server keeps a `ReplicationRecord` (`net/snapshot.rs`)
  updated wherever it accepts a change, the host's own included: accepted
  spawns with their ids and spawner, destroyed scene-file (range 0) ids,
  owners, the last enabled state set on each component, and the latest
  relayed payload of each synchronized component. Syncs are sent unreliably,
  so a component that stops sending would otherwise never reach a joiner.
- **Order.** The moment the transport reports the client, `Server::update`
  sends it `SelfConnected`, then `JoinSnapshot` chunks of `SnapshotEntry` in
  apply order (destroys of scene-file objects, prefab spawns with owner, ids
  and place, destroys of spawned objects whose prefab siblings survive, ownership,
  component enabled states), then one routed `SnapshotComponent` per latest
  payload, which a synchronized component shows until its first live sync.
- **Channel.** All of them, and every live lifecycle message, travel on the
  reliable ordered channel, and the snapshot is sent before anything else is
  relayed to the client. So the client applies its snapshot spawns after it
  knows its id, and every later change lands after the snapshot. The host
  never receives one.
- **Size.** Chunks are at most `SNAPSHOT_CHUNK_BYTES`. The whole snapshot must
  fit the joiner's free reliable-channel memory (5 MiB in renet's default `ConnectionConfig`)
  less `SNAPSHOT_LIVE_HEADROOM_BYTES`, since overflowing it disconnects the
  client. A larger snapshot is cut to the prefix that fits, dropping the
  latest payloads first, with a warning naming its size.

Network components do not support disabling yet
([Component Enabled State](../scene/component-enabled-state.md#opting-in)).
