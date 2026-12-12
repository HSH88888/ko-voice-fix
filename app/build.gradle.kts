plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
    id("org.jetbrains.kotlin.plugin.compose")
}

android {
    namespace = "com.hsh.kovoicefix"
    compileSdk = 34

    defaultConfig {
        applicationId = "com.hsh.kovoicefix"
        minSdk = 26
        targetSdk = 34
        versionCode = 6
        versionName = "1.1.0"
        resourceConfigurations += listOf("ko", "en")
        // 교정 엔진(.so)은 폰(arm64)에만 싣는다
        ndk { abiFilters += listOf("arm64-v8a") }
    }

    signingConfigs {
        create("kvf") {
            storeFile = file("ko-voice-fix.keystore")
            storePassword = "kovoicefix2026"
            keyAlias = "kovoicefix"
            keyPassword = "kovoicefix2026"
        }
    }

    buildTypes {
        getByName("debug") {
            if (file("ko-voice-fix.keystore").exists()) signingConfig = signingConfigs.getByName("kvf")
        }
        getByName("release") {
            isMinifyEnabled = true
            isShrinkResources = true
            proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"), "proguard-rules.pro")
            // 서명키는 저장소에 올리지 않는다. 키가 없는 곳(자동 빌드)에서는 서명 없이 빌드한다
            if (file("ko-voice-fix.keystore").exists()) signingConfig = signingConfigs.getByName("kvf")
        }
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
    kotlinOptions { jvmTarget = "17" }

    buildFeatures { compose = true }

    testOptions {
        unitTests.isIncludeAndroidResources = true
        unitTests.all {
            it.maxParallelForks = 1
            it.jvmArgs("-XX:ActiveProcessorCount=1", "-XX:MaxMetaspaceSize=384m", "-Xmx1100m")
            System.getenv("HOME")?.let { h -> it.systemProperty("user.home", h) }
            it.maxHeapSize = "2g"
            // 컴퓨터용 엔진(rust/build.sh --host) — 화면 시험이 JNI 다리를 그대로 지난다
            it.systemProperty("java.library.path", file("$rootDir/build/host-lib").absolutePath)
            // Robolectric 이 받는 안드로이드 jar(100MB+)와 임시 파일은 넉넉한 곳에 둔다
            val tmp = file("$rootDir/build/tmp-test").apply { mkdirs() }
            it.systemProperty("java.io.tmpdir", tmp.absolutePath)
            it.systemProperty("robolectric.dependency.dir", file("$rootDir/build/robolectric").apply { mkdirs() }.absolutePath)
        }
    }

    packaging {
        // 이미 압축된 모델(.kvf)은 그대로 넣는다
        resources.excludes += setOf("META-INF/*.kotlin_module")
    }
}

dependencies {
    val bom = platform("androidx.compose:compose-bom:2024.09.00")
    implementation(bom)
    implementation("androidx.core:core-ktx:1.13.1")
    implementation("androidx.activity:activity-compose:1.9.2")
    implementation("androidx.lifecycle:lifecycle-runtime-ktx:2.8.6")
    implementation("androidx.compose.ui:ui")
    implementation("androidx.compose.ui:ui-tooling-preview")
    implementation("androidx.compose.foundation:foundation")
    implementation("androidx.compose.material3:material3")
    debugImplementation("androidx.compose.ui:ui-tooling")

    testImplementation(bom)
    testImplementation("junit:junit:4.13.2")
    testImplementation("androidx.test.ext:junit:1.2.1")
    testImplementation("org.robolectric:robolectric:4.13")
    testImplementation("androidx.compose.ui:ui-test-junit4")
    // Robolectric 화면 시험이 쓰는 빈 ComponentActivity — debug 변형의 manifest 에만 들어간다
    debugImplementation("androidx.compose.ui:ui-test-manifest")
}
