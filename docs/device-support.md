# Help support your mic

Castlight can already spot the QuadCast S, QuadCast 2 S and DuoCast, but it
doesn't control their lights yet. Nobody has tested it on one, and we don't
want to send untested commands to your mic.

If you own one of them, you can fix that in about ten minutes. You don't need
to know anything about code. You run one command, watch your mic, and answer
a few questions about what the lights did.

## What you need

- A Windows PC with the mic plugged in
- `castlight.exe` from the [latest release](https://github.com/ShayanGsh/castlight/releases/latest)
  (version 0.2.0 or newer)
- A free [GitHub account](https://github.com/signup), to post the results

## Step 1: Close other lighting apps

Quit NGENUITY (and Castlight, if it's running) from the system tray. Only one
app can drive the lights at a time.

## Step 2: Run the test

Open PowerShell in the folder where you saved `castlight.exe` and run:

```powershell
.\castlight.exe probe
```

It will:

1. Find your mic and ask you to confirm it's the right one.
2. Ask before it sends anything to the mic.
3. Light the mic up in a few patterns, one at a time, about 6 seconds each.
4. After each pattern, ask what you saw. Just type the letter that fits.

Look at the mic, not the screen, during each pattern. If you're not sure what
you saw, pick "something else" and describe it in a few words. That's useful
too.

The test only sends the same kind of lighting commands NGENUITY does. When it
ends, or if you press Ctrl+C, the mic goes back to its normal lighting.

## Step 3: Send us the report

When the test finishes it saves `castlight-probe-report.md` in the same
folder and prints it on screen.

[Open a device support report](https://github.com/ShayanGsh/castlight/issues/new?template=device-support.yml),
pick your mic, and paste the report in. A photo of the mic during one of the
patterns is a nice extra, but not required.

That's it. We'll use the answers to turn on support for your mic and may ask
you to try a test build afterwards.

## If the test can't find your mic

Run this in PowerShell and paste the output into the issue instead:

```powershell
Get-PnpDevice -PresentOnly | Where-Object { $_.InstanceId -match 'VID_(03F0|0951)' } | Select-Object FriendlyName, InstanceId
```

It lists the HyperX USB devices Windows sees, which tells us which version
of the mic you have.

## For developers: other mics

For a mic with an unknown protocol, the most useful thing is a USB capture of
NGENUITY changing the lights:

1. Install [Wireshark](https://www.wireshark.org/) with the USBPcap option.
2. Start a capture on the USB root hub the mic is connected to.
3. In NGENUITY, change one thing at a time (one zone, one color, one
   brightness) and note the time of each change.
4. Stop the capture and attach the `.pcapng` file to an issue with your notes.

Pull requests are welcome too. The protocol lives in
`crates/castlight-core/src/protocol.rs` and the supported models in
`crates/castlight-core/src/model.rs`.
