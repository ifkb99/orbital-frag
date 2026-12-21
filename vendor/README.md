# Patched copies of other crates

`Cargo.toml` uses these in place of the published versions, through `[patch.crates-io]`. Each is the
published crate with a small fix that the published version doesn't have yet. When a new version has the fix, delete
the folder and its line in `[patch.crates-io]`, and update.

Run a copy's own tests with `cargo test -p <crate> --lib`. The Dockerfile's tests stage runs them on every deploy.

## lightyear_transport 0.31.0

From https://github.com/cBournhonesque/lightyear, under the MIT or Apache 2.0 license, like the original.

Reassembling a message that came in pieces, it reserved room for the whole message as soon as the first piece
arrived, from the number of pieces the sender claimed. One small packet claiming 2^40 pieces made it ask for a
terabyte, and the program ended. Anyone connected to a server could stop it like that. Now:

- A message may have at most 128 pieces, about 150 KB. Orbifrag's largest message, the map, has 4; the test
  `the_map_arrives_in_a_few_pieces` in orbifrag-core fails if it grows past 16.
- At most 16 messages may be half received at once, in one channel of one connection, so many small packets can't
  each reserve room of their own. Kept generous: a piece turned away here has already been acknowledged, so a message
  on a reliable channel would never arrive.

A packet breaking either rule is dropped, like any other bad packet. The changes are `MAX_FRAGMENTS` and
`MAX_PENDING` in `src/channel/fragments/receive.rs`, with the tests `a_claimed_fragment_count_is_not_believed_blindly`
and `only_a_few_messages_may_be_half_received`, and `TooManyFragmentedMessages` in `src/channel/receive.rs`.

An ordered reliable channel holds messages that came early, until the one before them arrives. A peer could leave
out one message and send the rest, and all of it was kept. Ported from upstream's #1824 (17 December 2026), with a
smaller limit: at most 8 MB held per channel, and each message counts as at least a packet, since it keeps its packet in
memory. `MAX_HELD_ORDERED_BYTES` in `src/channel/receive.rs`, with the tests
`ordered_reliable_caps_the_bytes_it_holds_ahead` and `ordered_reliable_counts_tiny_messages_as_packets`.

`changed_packets_never_panic` in `src/plugin.rs` sends 30,000 real packets, changed at random, through the receive
path.

For messages in pieces, upstream fixed the size after 0.31.0 came out: lightyear's main branch caps a message at 16 MB (#1808,
27 October 2026). It doesn't limit how many messages may be half received, so with 16 MB each, many small packets can
still reserve a lot. Before deleting this copy for a newer version, check that it limits that too, or keep a patch
for it.
