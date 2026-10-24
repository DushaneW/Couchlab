#!/usr/bin/env bash
# Builds and tests the Couchlab TV app without Gradle or the Android Gradle
# Plugin, using only the SDK command-line tools. See tv/README.md.
#
#   ./build.sh test      JVM unit tests of the core (no Android SDK needed)
#   ./build.sh art       regenerate launcher banner/icon in res/
#   ./build.sh preview   render documentation previews to build/previews
#   ./build.sh apk       compile, dex, package, align and sign build/couchlab-tv.apk
#   ./build.sh all       test + apk (default)
#
# Tool locations can be overridden: ANDROID_JAR, AAPT, DX or D8, ZIPALIGN,
# APKSIGNER, JUNIT_JAR, HAMCREST_JAR. Release signing: KEYSTORE, KEYSTORE_PASS,
# KEY_ALIAS; without them a throwaway debug key is generated in build/.
set -euo pipefail
cd "$(dirname "$0")"

ANDROID_JAR=${ANDROID_JAR:-/usr/lib/android-sdk/platforms/android-23/android.jar}
AAPT=${AAPT:-aapt}
ZIPALIGN=${ZIPALIGN:-zipalign}
APKSIGNER=${APKSIGNER:-apksigner}
JUNIT_JAR=${JUNIT_JAR:-/usr/share/java/junit4.jar}
HAMCREST_JAR=${HAMCREST_JAR:-/usr/share/java/hamcrest-core.jar}
B=build

# Java on Windows (Git Bash / MSYS) separates classpath entries with ';'.
case "$(uname -s)" in
  # Git Bash would otherwise rewrite the mixed 'build/x;C:/...' arguments.
  MINGW*|MSYS*|CYGWIN*) CPS=';'; export MSYS_NO_PATHCONV=1 ;;
  *) CPS=':' ;;
esac

core_sources() { find src/main/java/app/couchlab/tv/core -name '*.java' | sort; }

jvm_compile() {
  rm -rf "$B/jvm" && mkdir -p "$B/jvm"
  # Core and tools on the host JVM. --release 8 matches the Java level used for Android.
  javac --release 8 -Xlint:all -Xlint:-options -Werror -d "$B/jvm" \
    $(core_sources) $(find src/tools/java -name '*.java' | sort)
}

cmd_test() {
  jvm_compile
  mkdir -p "$B/jvm-test"
  javac --release 8 -Xlint:all -Xlint:-options -Werror -cp "$B/jvm$CPS$JUNIT_JAR" -d "$B/jvm-test" \
    $(find src/test/java -name '*.java' | sort)
  local classes
  classes=$(cd src/test/java && find . -name '*Test.java' | sed 's|^\./||; s|\.java$||; s|/|.|g' | sort)
  java -Dcouchlab.fonts=assets/fonts -cp "$B/jvm$CPS$B/jvm-test$CPS$JUNIT_JAR$CPS$HAMCREST_JAR" org.junit.runner.JUnitCore $classes
}

cmd_art() {
  jvm_compile
  java -Djava.awt.headless=true -cp "$B/jvm" app.couchlab.tv.tools.Render art assets/fonts res
}

cmd_preview() {
  jvm_compile
  java -Djava.awt.headless=true -cp "$B/jvm" app.couchlab.tv.tools.Render preview assets/fonts "$B/previews"
}

cmd_apk() {
  [ -f "$ANDROID_JAR" ] || { echo "android.jar not found at $ANDROID_JAR (set ANDROID_JAR)"; exit 1; }
  rm -rf "$B/gen" "$B/classes" "$B/apk" && mkdir -p "$B/gen" "$B/classes" "$B/apk"

  "$AAPT" package -f -m -J "$B/gen" -M AndroidManifest.xml -S res -I "$ANDROID_JAR"

  # Compiled against the API 23 android.jar with -Werror: any call to a newer
  # API fails the build instead of crashing on older TVs.
  javac -source 8 -target 8 -Xlint:all -Xlint:-options -Werror \
    -bootclasspath "$ANDROID_JAR" -d "$B/classes" \
    $(find src/main/java -name '*.java' | sort) $(find "$B/gen" -name '*.java')

  if [ -n "${D8:-}" ]; then
    "$D8" --min-api 23 --lib "$ANDROID_JAR" --output "$B/apk" $(find "$B/classes" -name '*.class')
  else
    ${DX:-dalvik-exchange} --dex --min-sdk-version=23 --output="$B/apk/classes.dex" "$B/classes"
  fi

  "$AAPT" package -f -M AndroidManifest.xml -S res -A assets -I "$ANDROID_JAR" -F "$B/apk/unaligned.apk"
  # aapt adds the dex itself, so no separate zip tool is needed.
  (cd "$B/apk" && "$AAPT" add -f unaligned.apk classes.dex >/dev/null)
  "$ZIPALIGN" -f -p 4 "$B/apk/unaligned.apk" "$B/apk/aligned.apk"

  if [ -z "${KEYSTORE:-}" ]; then
    KEYSTORE="$B/debug.keystore"; KEYSTORE_PASS=android; KEY_ALIAS=couchlabdebug
    [ -f "$KEYSTORE" ] || keytool -genkeypair -keystore "$KEYSTORE" -storepass "$KEYSTORE_PASS" \
      -keypass "$KEYSTORE_PASS" -alias "$KEY_ALIAS" -keyalg RSA -keysize 2048 -validity 3650 \
      -dname "CN=Couchlab debug" >/dev/null
  fi
  "$APKSIGNER" sign --ks "$KEYSTORE" --ks-pass "pass:$KEYSTORE_PASS" --ks-key-alias "${KEY_ALIAS}" \
    --out "$B/couchlab-tv.apk" "$B/apk/aligned.apk"
  "$APKSIGNER" verify "$B/couchlab-tv.apk"
  echo "built $B/couchlab-tv.apk"
}

case "${1:-all}" in
  test) cmd_test ;;
  art) cmd_art ;;
  preview) cmd_preview ;;
  apk) cmd_apk ;;
  all) cmd_test; cmd_apk ;;
  *) echo "unknown command $1"; exit 2 ;;
esac
