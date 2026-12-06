// SPDX-License-Identifier: GPL-3.0-or-later
plugins {
    // 2.3.21 works with Gradle 7.6.3 up to Gradle 9 (2.0.x stops at Gradle 8).
    kotlin("jvm") version "2.3.21"
}

repositories {
    mavenCentral()
}

dependencies {
    testImplementation(kotlin("test"))
    // Gradle 9 no longer brings the JUnit Platform launcher by itself; its
    // version comes from the JUnit that kotlin("test") uses.
    testRuntimeOnly("org.junit.platform:junit-platform-launcher")
}

tasks.test {
    useJUnitPlatform()
}
