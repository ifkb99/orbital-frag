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
