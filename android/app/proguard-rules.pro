-keep class hev.htproxy.TProxyService { *; }
-keep class com.imobox.android.bridge.NativeBridge { *; }
-keepattributes *Annotation*, InnerClasses
-dontnote kotlinx.serialization.**
-keepclassmembers class com.imobox.android.**$$serializer {
    public static final ** INSTANCE;
}
-keep class com.imobox.android.** {
    *** Companion;
}
-keepclasseswithmembers class com.imobox.android.** {
    kotlinx.serialization.KSerializer serializer(...);
}
