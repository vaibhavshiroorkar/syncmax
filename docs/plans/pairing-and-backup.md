# Easier pairing, device types, many devices, and an archive

The user's ideas of 2026-12-19, with the answers they accepted. Nothing
here is built yet.

Labels: V verified (how), A assumed, U unknown.

## Pairing: easier, still without an account

Rejected: a username or Google login as identity. Either needs a server
that knows who owns which device; whoever breaks it could add a device
to a folder, and it breaks the "no account" promise (plan, "Secure and
private").

Planned instead:

1. **Nearby pairing.** Devices on the same Wi-Fi find each other
   ("Vaibhav's PC is nearby"). Tap it; both screens show the same
   6-digit number; confirm on both. U: whether iroh's local discovery
   is enough or an mDNS step is needed.
2. Partly built on 2027-01-02 (D61): the others learn about a new device,
   per folder and without signatures. **Pair once per group.** A new device joins the group, not one
   folder: it is offered every folder, and the other devices learn
   about it through the signed membership log (SECURITY.md row 5, not
   built). Security work: tests first.
3. QR and the typed code stay for devices on different networks.

## Device type

Each device sends its type (phone, tablet, laptop, desktop, server) and
OS when it pairs. The devices list (app-settings G2) shows an icon. S.

## More than two devices

Each folder already takes any number of devices (A: the engine keeps a
version vector per device; no 3-device test run on 2026-12-19). Two
set-ups the user wants:

- **All alike**: two-way on every device (the default).
- **One feeds the rest**: send only on one device, receive only on the
  others (folder-options Part 2).

Add a 3-device simulator scenario and an end-to-end test.

## The middle man (cloud peer)

Built in M3 (encrypted; history-safe). The app screen for it,
app-settings G13, moves from Preview 2 to 0.4.

## Archive role

A device, drive, NAS or cloud peer set as **Archive**:

- receives everything and sends nothing;
- keeps files other devices delete;
- keeps old versions for as long as the user picks, or forever.

A mistake on any device can then be undone from the archive. Builds on
receive only and "keep files deleted elsewhere" (folder-options Part 2).
Never-lose-data rules: simulator tests first. A cloud peer as archive
also needs its GC to keep every version (D18): U how much space that
costs.
