# cpal microphone reproduction (Android)

Opens the microphone again and again with cpal's `realtime` feature and compares the frames that arrive with the clock.
On some phones a low latency input stream permanently delivers too few frames, and AAudio reports no error.

It expects a cpal checkout in `../cpal`.

```sh
./run.sh build                      # works with unmodified cpal: low latency input only
./run.sh build fix                  # needs the branch with `Device::low_latency_input`: compares both modes
ANDROID_SERIAL=... ./run.sh phone   # installs, runs for about a minute, prints the result, uninstalls
```

Each mode is opened 20 times, in turns, beside one output stream of 192 frames that stays open. `LOSS` marks streams below 97 % of the frames.
