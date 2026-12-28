# Protocol

Version 1. One computer **drives** (Windows: it has the mouse and the keyboard) and the other one **obeys** (Linux). The one that drives always starts the connection, so nothing listens on it.

## Finding a device

The one that obeys listens on port **47331**, UDP and TCP. The one that drives sends `{"vado":1,"ask":true}` by UDP to every network it is in, and gets `{"vado":1,"id","name","kind","port"}` back. This is only a hint: TLS proves who it is. `kind` is `windows`, `deck` or `linux`. The person can also type the address.

## Identity and encryption

Each device makes a P-256 key and a self-signed certificate the first time. Its `id` is the SHA-256 of the certificate, in hexadecimal. Everything travels in TLS 1.3 with certificates on both sides, over TCP or Bluetooth alike. Once linked, a device only accepts the exact certificates of the linked ones; names, dates and issuers mean nothing.

## Messages

Four bytes with the size (big-endian, 1 MiB at most) and a JSON object with its `type`.

## Pairing

Both people open "Link a computer". There is no list of certificates yet, so six digits prove that nobody is in the middle:

1. A → B `pair`: `protocol`, `name`, `kind`, `cert`, `bluetooth`, and `commit` = SHA-256(nonce A, certificate A).
2. B → A `pair`: `name`, `kind`, `nonce`, `bluetooth`. Or `reject` when its linking screen is closed.
3. A → B `reveal`: `nonce`, which has to match `commit`.
4. Both show SHA-256("vado-pair-1", certificate A, certificate B, nonce A, nonce B) modulo 1 000 000.
5. Both send `confirm` with `ok`. They are linked only when both people said yes.

## Driving

The one that drives sends `drive` with `protocol`. The other one answers `ready` with the `width` and `height` of its desktop, or `reject` with a `reason`: `version`, `busy`, or `no_hands` (Linux does not allow the virtual devices).

From then on there are no more messages, only events of five bytes: a tag and four bytes, big-endian.

| Tag | Event | Four bytes |
|---|---|---|
| 1 | Move | x and y, from 0 to 65535 across the whole desktop |
| 2 | Wheel | x and y, signed; 120 is one step |
| 3 | Key or button | Linux's code (evdev), and whether it is down |
| 4 | Enter: the cursor arrives | – |
| 5 | Leave: the cursor goes away, and whatever is held is let go | – |
| 6 | Ping | milliseconds |
| 7 | Pong, back from the one that obeys | the same milliseconds |
| 8 | Size, from the one that obeys | the new width and height |
| 9 | Fetch: asks for what is on the clipboard of the one that obeys, if it is new | – |
| 10 | Clip: what is on a clipboard comes next | 0 for text or 1 for an image, and three bytes with the size |
| 11 | Piece of it | four bytes; the last one can have some more than what is missing |
| 12 | Got: how much of the clipboard that is coming has arrived | the size |
| 13 | Files: some were copied on the one that obeys | the number to ask for them |

Movements say places, not distances, so the one that drives always knows where the cursor is and when it reaches the edge to come back. Movements that wait together are joined into the last one: at least 3 ms apart over WiFi and 10 ms over Bluetooth. Keys never are.

After `Leave` comes one more movement, to the middle of the right side: there only the tip of the cursor is seen, and whoever uses that computer by hand finds it as always.

There is a ping every 500 ms. While the cursor is on the other computer, after 2.5 s without a word (4 s over Bluetooth) the other one is gone; while it is not, after 8 s (10 s), so that a short pause of the network cuts nothing. Then the mouse and the keyboard go back to Windows, and Linux lets go of whatever was held.

### Clipboard

What was copied goes with the cursor. The one that drives sends its clipboard after `Enter`, and asks for the other one with `Fetch` after `Leave`; both only when it is not what they already have in common. Text is UTF-8 with the line ends of Linux, and images are PNG with 8 bits and alpha. At most 16 MiB, or 512 KB over Bluetooth, a little at a time between the movements. The one that receives says with `Got` how much has arrived, and no more than 64 KiB (4 KiB over Bluetooth) are on their way without that: in a slow network, the mouse and the pings would wait behind them.

`drive` and `ready` say `"clipboard": 2` when they know about this. With anything else (0.1.1 said `true`, and had no `Got`) these events are not used, so that older versions still work.

### Files

Files go over the network but never over Bluetooth, and by a connection of their own, so that the mouse does not wait behind them. `drive` and `ready` say `"files": true` when they can. The one that drives always starts that connection, with the same certificates, and only while it drives the other one:

- For its own files, it sends `files` right away.
- For the ones of the other computer, it got the event `Files` with a number. It sends `want` with that `offer`, and the other one answers `files`, or `reject` when something else was copied since.

From then on it is the same in both directions. `files` says the `count` and the `size` of all of them; at most 10 000 and 2 GiB. The one that receives answers `go`, or `reject` with a `reason`. Then come `folder` and `file` messages, folders before what they have inside, with their `path` as a list of names, `size` and `time` (milliseconds since 1970). After each `file` come its bytes. `end` is the last one, and `done` is the answer once they are on the clipboard.

Each file or folder counts as 256 bytes plus its size. For each 32 KiB that arrive, the one that receives sends one byte back, and no more than 128 KiB are on their way without it.

Names are changed when the system that receives does not allow them, and nothing can be written outside of the new folder made for each copy. Links inside of folders are left out. The one that receives keeps the last two copies, for a day at most after Vado starts again.

When something else is copied meanwhile, the one that receives cuts the connection and takes the new thing.

## Bluetooth

The same TLS and the same messages, over RFCOMM **channel 25**, between two systems that are paired. While its linking screen is open, the one that obeys announces 18 bytes of manufacturer data (company `0xffff`): `VDO1`, the first 8 bytes of its id, and the 6 of its Bluetooth address.

In automatic, WiFi goes first. When it does not answer, Bluetooth; and while on Bluetooth, WiFi is tried again every 20 s and taken when the cursor is not on the other computer.
