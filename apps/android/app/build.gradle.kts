plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
    id("org.jetbrains.kotlin.plugin.compose")
}

val coreOutput = rootProject.file("../../target/android-core")
val lockFile = rootProject.file("../../Cargo.lock")
val verifierVersion = providers.fileContents(layout.file(provider { lockFile })).asText.map { lock ->
    Regex("name = \"rustls-platform-verifier-android\"\\s+version = \"([^\"]+)\"")
        .find(lock)?.groupValues?.get(1) ?: error("Falta rustls-platform-verifier-android en Cargo.lock")
}

android {
    namespace = "com.naikercodes.codedesk"
    compileSdk = 36
    defaultConfig {
        applicationId = "com.naikercodes.codedesk"
        minSdk = 24
        targetSdk = 36
        versionCode = 3
        versionName = "0.3.0-phase1"
        ndk { abiFilters += "arm64-v8a" }
        testInstrumentationRunner = "androidx.test.runner.AndroidJUnitRunner"
    }
    buildFeatures { compose = true; buildConfig = true }
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
    kotlinOptions { jvmTarget = "17" }
    sourceSets["main"].apply {
        java.srcDir(coreOutput.resolve("kotlin"))
        jniLibs.srcDir(coreOutput.resolve("jniLibs"))
    }
    packaging {
        jniLibs.useLegacyPackaging = false
        resources.excludes += "/META-INF/{AL2.0,LGPL2.1}"
    }
    buildTypes {
        release {
            isMinifyEnabled = false
            proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"), "proguard-rules.pro")
        }
    }
}

val verifyNativeCore by tasks.registering {
    doLast {
        check(coreOutput.resolve("jniLibs/arm64-v8a/libcodedesk_mobile_core.so").isFile &&
            coreOutput.resolve("kotlin/com/naikercodes/codedesk/core/codedesk_mobile_core.kt").isFile) {
            "Compila mobile-core y genera Kotlin primero: consulta docs/android-phase-1.md"
        }
    }
}
tasks.named("preBuild") { dependsOn(verifyNativeCore) }

dependencies {
    implementation(platform("androidx.compose:compose-bom:2025.10.01"))
    implementation("androidx.activity:activity-compose:1.11.0")
    implementation("androidx.compose.material3:material3")
    implementation("androidx.compose.material:material-icons-extended")
    implementation("androidx.compose.ui:ui-tooling-preview")
    debugImplementation("androidx.compose.ui:ui-tooling")
    implementation("androidx.lifecycle:lifecycle-viewmodel-compose:2.9.4")
    implementation("androidx.lifecycle:lifecycle-runtime-compose:2.9.4")
    implementation("org.jetbrains.kotlinx:kotlinx-coroutines-android:1.10.2")
    implementation("net.java.dev.jna:jna:5.18.1@aar")
    implementation("org.rustls:rustls-platform-verifier:${verifierVersion.get()}")
    implementation("androidx.camera:camera-core:1.4.2")
    implementation("androidx.camera:camera-camera2:1.4.2")
    implementation("androidx.camera:camera-lifecycle:1.4.2")
    implementation("androidx.camera:camera-view:1.4.2")
    implementation("com.google.zxing:core:3.5.3")
    testImplementation("junit:junit:4.13.2")
    androidTestImplementation("androidx.test.ext:junit:1.3.0")
    androidTestImplementation("androidx.test:runner:1.7.0")
}
