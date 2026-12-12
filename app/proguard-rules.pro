# JNI 는 이름으로 함수를 찾으므로 지우면 안 된다
-keepclasseswithmembernames class * { native <methods>; }
-keep class com.hsh.kovoicefix.NativeVoiceFix { *; }
-keep class com.hsh.kovoicefix.MainActivity { *; }
