# Patched copies of other crates

`Cargo.toml` uses these in place of the published versions, through `[patch.crates-io]`. Each is the
published crate with a small fix that the published version doesn't have yet. When a new version has the fix, delete
the folder and its line in `[patch.crates-io]`, and update.

Run a copy's own tests with `cargo test --manifest-path vendor/<crate>/Cargo.toml --lib`.

## lightyear_transport 0.31.0

From https://github.com/cBournhonesque/lightyear, under the MIT or Apache 2.0 license, like the original.

Reassembling a message that came in pieces, it reserved room for the whole message as soon as the first piece
arrived, from the number of pieces the sender claimed. One small packet claiming 2^40 pieces made it ask for a
terabyte, and the program ended. Anyone connected to a server could stop it like that. Now a message may have at most
4096 pieces, about 5 MB, and a packet claiming more is dropped. The change is `MAX_FRAGMENTS` in
`src/channel/fragments/receive.rs`, with the test `a_claimed_fragment_count_is_not_believed_blindly`.
