# Evidence: dialing a peer through the relays of a shared list

Measured on 2026-12-01 with iroh 1.3.0 (the version the app uses), on one machine, with local iroh test relays on
loopback and no internet. It backs the Background section and the success criteria of
[spec 105](../../spec.md).

Device B sits on exactly one relay (its home relay). Device A is a fresh endpoint in every case, because iroh keeps
what it learned about a peer and a later case would otherwise succeed on information an earlier case gave it. A is
told only the relay URLs named in the case, never B's direct addresses (except in S11), so the first path is a relay.

| Case                                                                       | Result  | Time (ms) | Notes                                                                   |
| -------------------------------------------------------------------------- | ------- | --------- | ----------------------------------------------------------------------- |
| S1 B's relay URL is known                                                  | OK      | 20        | starts on the relay, direct path after 1.5 s                            |
| S2 all three relay URLs of the list, B is on one                           | OK      | 11        | same                                                                    |
| S3 A's own list lacks B's relay, the URL is given                          | OK      | 35        | a URL given by the caller is enough                                     |
| S4 only B's endpoint id, no address information                            | FAILED  | 0         | "No addressing information available"                                   |
| S5 all URLs of the list, but B is on none of them                          | FAILED  | 15001     | gave up after 15 s                                                      |
| S6 the list has a stopped relay (connection refused) besides B's           | OK      | 33        | the dead entry costs nothing                                            |
| S7 the list has a black-hole relay (no answer) besides B's                 | OK      | 23        | the silent entry costs nothing                                          |
| S8 ten relay URLs, B is on one                                             | OK      | 37        |                                                                         |
| S11 B's full address: relay and direct addresses, as in a presence message | OK      | 15        | starts on the **direct** path (`ip*`), the relay stays open as a backup |
| S9a B moved to another relay, A dials the old single URL                   | FAILED  | 15001     | a stale single URL is lost                                              |
| S9b B moved to another relay, A dials every URL of the list                | OK      | 25        |                                                                         |
| S10 B's relays {2, 4} overlap A's list {1, 2, 3} in relay 2 (10 runs)      | 6 of 10 | n/a       | B chose a relay A does not try in 4 runs, and failed                    |

## What it shows

- Given only relay URLs, a connection starts on the relay and moves to a direct path (`relay*` then `relay+ip*`), as
  the iroh documentation says. Given the relay **and** direct addresses together, as a presence message does, it
  starts on the direct path at once when those addresses are reachable (S11, loopback standing in for one network).
- Address information is required (S4), but a relay URL can come from anywhere, not only from the peer (S3).
- Dialing every relay of a list works and bad entries do not slow it (S2, S6, S7, S8).
- A single remembered relay URL goes stale when the peer moves (S9a); the list does not (S9b).
- Overlap of two lists is not enough (S10): a peer is reachable only at its home relay, so the relay it picked must
  be one the dialer tries. This is why FR-003 asks the device to keep its home relay among the relays its peers
  still try during the grace period.

## Limits

One run per case on one machine, except S10. Times are loopback times and say nothing about real networks. No NAT,
no mobile network, no public relays, and no direct addresses were involved. The plan must repeat the decisive cases
on real devices.

## Run it

From this directory, with a Rust toolchain recent enough for iroh 1.3 (the app's pinned toolchain works):

```sh
cargo run
```

The test relays use self-signed certificates and the endpoints skip certificate verification; that is for this
experiment only.
