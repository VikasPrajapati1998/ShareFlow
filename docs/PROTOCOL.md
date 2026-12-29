# ShareFlow protocol and security design

Protocol version: 1. The sender listens, the receiver connects.

## 1. Discovery

The sender opens a TCP listener on a random free port only while a send session is
active, and advertises it as `_shareflow._tcp.local.` over mDNS. The TXT record holds the
protocol version, a random session identifier, the device name and the operating system.

The pairing code, or anything computed from it alone, is never advertised: a six-digit
code has only a million values, so even a salted hash would be searched in milliseconds.
A consequence is that a receiver which finds several senders cannot know which one owns
the code, so it asks the user to choose.

## 2. Encrypted channel

Every connection, on every transport, is TLS 1.3 (rustls). The sender uses a new
self-signed certificate per session. TLS alone is not authenticated at this point, since
nobody vouches for that certificate; step 3 supplies the authentication.

## 3. Pairing

Both sides run SPAKE2 (a password-authenticated key exchange) with the six-digit code as
the password. The result is combined with the TLS exporter value of this connection:

    prk            = HKDF-Extract(salt = TLS exporter, ikm = SPAKE2 key)
    confirm key    = HKDF-Expand(prk, "shareflow v1 confirm")
    resume secret  = HKDF-Expand(prk, "shareflow v1 resume")
    verification   = HKDF-Expand(prk, "shareflow v1 verification") shown as four digits
    proof of role  = HMAC(confirm key, role | TLS exporter)

The role ("shareflow receiver" or "shareflow sender") is inside the MAC, so a proof cannot be
sent back to its author. The receiver sends its proof first; the sender answers only if it is
right. Each step must finish within 8 seconds.

| Threat | Why it fails |
|---|---|
| Eavesdropping | TLS 1.3 |
| Offline guessing of the code | SPAKE2 reveals nothing that can be tested offline |
| Online guessing | An attempt is counted before it is answered; the code locks after 5 failures, and each code expires (5 minutes by default) |
| Man in the middle | The two TLS connections have different exporter values, so the confirmations never match |
| Replay | The exporter and the SPAKE2 messages are new for each connection |
| Guessing in parallel | Handshakes run in parallel, but the shared counter is raised first, so 5 stays the total |
| Blocking the sender | At most 16 handshakes at once and 3 per remote address |
| Reusing an old code | Codes are numbered; an attempt that began with a replaced code is refused |

A code is used up by one successful pairing. After pairing, the sender must confirm the
receiver before any file names are disclosed, and the receiver must approve the offer
before any content is sent.

What remains: an active attacker on the network has at most 5 guesses in 1,000,000 per
code, and must also be confirmed by the sender on screen.

## 4. Frames

    u32 length (big endian) | u8 type | payload

Control payloads are JSON. Before pairing is confirmed a frame may be at most 4 KiB,
afterwards 8 MiB. A frame of an unknown type, an oversized frame, or a frame that is not
expected in the current state ends the session.

| Type | Direction | Purpose |
|---|---|---|
| Hello | receiver to sender | version, and Pair (SPAKE2 message) or Resume (transfer ID and MAC) |
| HelloReply | sender to receiver | SPAKE2 message or resume MAC |
| Confirm | both | pairing confirmation MAC |
| Device | both | device name and operating system |
| Offer | sender to receiver | the manifest |
| Accept | receiver to sender | per file: start at byte N, or skip |
| FileStart, Data, FileEnd | sender to receiver | content |
| AllSent, Complete, Bye | both | orderly finish |
| Ping | both | sent every 5 s when idle; 20 s of silence counts as a lost connection |
| Fail | both | an error code; ends the session |

## 5. Manifest

Transfer ID; for each entry: file ID, name, relative path, size, SHA-256, MIME type, kind.
The receiver treats all of it as hostile: see `filesystem/safe_path.rs`. Paths that are
absolute or contain `..` are refused, other unusual characters are replaced, and the sum
of the sizes must be at most 20 GB (20 × 1024³ bytes).

## 6. Writing files

Content goes to a temporary staging folder inside the destination, is hashed as it arrives,
and is moved into place only after every file matches its checksum. An existing file is
replaced only if the user chose that. If moving fails halfway, the files already placed are
taken back and replaced files are restored. Once placing has begun, a cancel is ignored,
because the transfer is then about to succeed. Staging folders left by a crash are removed at
the next start.

## 7. Resuming

If the connection drops during the transfer, the receiver keeps its staged data, looks for
the sender again and reconnects for up to 2 minutes. It proves itself with a MAC made from
the resume secret and the new connection's TLS exporter, and the sender answers with its
own. The transfer continues at the byte offset the receiver reports, and the checksum
still covers the whole file. Resuming works while both applications stay open; closing
either one ends the transfer.

The same mechanism covers a connection that drops just before or after the approval, and one
that drops after the last byte: the receiver reconnects to deliver `Complete`, so the sender
does not report a failure for files that arrived.
