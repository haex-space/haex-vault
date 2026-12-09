plugins { id("com.android.application") }
android {
    namespace = "space.haex.spike114"
    compileSdk = 36
    defaultConfig {
        applicationId = "space.haex.spike114"
        minSdk = 29
        targetSdk = 36
        versionCode = 1
        versionName = "0"
    }
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
}
dependencies { implementation("com.squareup.okhttp3:okhttp:4.12.0") }
