# Rust calls these over JNI by name; R8 cannot see those calls.
-keep class dev.syncmax.syncmax.SafBridge { *; }
-keep class dev.syncmax.syncmax.Native { *; }
