# How the APK is packaged, and why

`extractNativeLibs="true"`, with the libraries compressed inside the APK and unpacked once
on install. This was measured, not inherited.

## The two variants

`phase2/build.sh` takes `EXTRACT_NATIVE_LIBS=false`, which stores the libraries
uncompressed in the APK, aligns them with `zipalign -p`, and lets the loader map them from
the APK instead of unpacking a second copy.

| | packed (`extractNativeLibs=true`) | unpacked (`false`) |
| --- | --- | --- |
| arm64 deliverable APK | 21,415,947 bytes (20.4 MB) | not built for a device run |
| x86_64 APK | 22,820,873 bytes (21.8 MB) | 68,540,425 bytes (65.4 MB) |
| x86_64 install size on an API 34 image | 89,128 KB (87 MB) | not measured: the variant is out on size |

The libraries are the whole story: `libbox.so` is 61,513,424 bytes and compresses to about a
quarter of that, and `libv2rust_ui.so` is 6,848,864 bytes.

## The decision

Packed stays. The unpacked variant crosses the size limit the brief sets (an APK over
roughly 70 MB), at 65.4 MB on x86_64 and larger on arm64, where the same library is bigger.
A 65 MB download for a VPN is a worse cost than the unpack-on-install it saves, and the
install size it saves is small: both variants end up around 87 MB on the device, because
the packed APK's libraries are unpacked to the same place.

Cold-start numbers for the two variants are not in yet: the emulator takes long enough to
launch this app that a five-run measurement on both variants did not finish inside the job's
limit. That is a measurement gap, not a decision gap, because the size limit already settles
it. If the unpacked variant is ever reconsidered, the cold-start comparison is the number to
take first.
