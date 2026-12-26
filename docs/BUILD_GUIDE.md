# Десктоп (Windows) және телефон (Android) сборкаларын жасау нұсқаулығы

Бұл нұсқаулық `crates/core` ішіндегі алгоритмді немесе UI кодын жаңартқаннан кейін Windows десктоп бағдарламасын (`dist\windows\Snake2048.exe`) және Android APK (`dist\android\Snake2048Assistant.apk`) сборкасын өз бетіңізше жинап, телефонға орнатуға арналған.

Барлық командалар жобаның түбір папкасынан (`D:\Projects\PET\2048`) PowerShell арқылы орындалады.

---

## 0. Жылдам реттілік (жаңа логика дайын болғанда)

1. Формат, Clippy және барлық Rust тесттерін тексеру.
2. (Қалауыңызша) 10 регрессия кейсін және толық ойын бенчмаркын тексеру.
3. Windows десктоп релиз сборкасын жинау (`build-desktop.ps1 -Release`).
4. Android `.so` + `.apk` сборкасын жинау (`build-android.ps1`) және телефонға `adb install -r` арқылы орнату.

---

## 1. Код пен алгоритмді тексеру (сборка алдында)

### Міндетті базалық тексеру (формат, lint, 284 тест)

```powershell
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --all-features --locked -- -D warnings
cargo test --workspace --all-features --locked
```

### Алгоритм регрессияларын тексеру (10 кейс + `--replay`)

Алдымен релиздік CLI бинарийлерді (`parallel-search` қосылған күйде) жинап, регрессия скриптін іске қосыңыз:

```powershell
cargo build --release -p snake2048-core --features parallel-search --bins --locked
.\scripts\check-solver-regressions.ps1
```

Нәтижелер `.tools\solver-regressions\results.json` файлына жазылады (барлығы `Complete`, `ideal=True`, `pass=True` болуы тиіс).

### Жылдам бенчмарк және нөлден толық 131072 ойынын тексеру

```powershell
# 512 жүрістік жылдам бенчмарк (performance-32768)
.\target\release\continuation-bench.exe docs\fixtures\performance-32768.json .tools\perf-check 512
.\target\release\continuation-bench.exe --replay docs\fixtures\performance-32768.json .tools\perf-check

# Нөлден толық 131072 идеал жылан ойыны (өндірістік параметрлер: width=128, depth=3)
.\target\release\apex-bench.exe 11 128 3 --until-game-over --trace=.tools\seed11-trace.jsonl
.\target\release\apex-bench.exe --replay=.tools\seed11-trace.jsonl
```

---

## 2. Десктоп (Windows) сборка жасау

> **Маңызды:**
> 1. Сборка бастамас бұрын ашық тұрған `Snake2048.exe` бағдарламасын **жабыңыз** — әйтпесе Windows файлды қайта жазуға рұқсат бермейді.
> 2. Әрдайым **`-Release`** жалаушасын қосыңыз! `-Release` жазылмаса, өте баяу `debug` нұсқасы жиналады.

```powershell
.\scripts\build-desktop.ps1 -Release
```

Бұл скрипт не істейді:
- `snake2048-desktop` крейтін `--release --locked` режимінде (`parallel-search` автоматты қосылады) жинайды.
- `target\release\snake2048-desktop.exe` файлын `dist\windows\Snake2048.exe` орнына көшіреді.
- `README.md` файлын `dist\windows\README.md` орнына көшіреді.

### Жиналғанын тексеру және іске қосу

```powershell
# target\release мен dist\windows файлдарының толық сәйкестігін (SHA-256) тексеру
(Get-FileHash target\release\snake2048-desktop.exe).Hash -eq (Get-FileHash dist\windows\Snake2048.exe).Hash

# Десктоп бағдарламаны іске қосу
.\dist\windows\Snake2048.exe
```

*(Ескерту: `scripts\build-desktop.ps1` тек `Snake2048.exe` мен `README.md` файлдарын жаңартады; `dist\windows` ішіндегі `ApexBench.exe` сияқты бөлек CLI құралдарды өзгертпейді.)*

---

## 3. Телефон (Android) сборка жасау және орнату

### Қажетті құралдардың осы компьютердегі жолдары

| Құрал | Жолы |
|---|---|
| **Android SDK + NDK `26.3.11579264`** | `D:\Projects\PET\bomberman\.tools\android-sdk` |
| **JDK 21** | `D:\Projects\PET\bomberman\.tools\jdk\jdk-21.0.13.1+2` |
| **ADB** | `D:\Projects\PET\bomberman\.tools\android-sdk\platform-tools\adb.exe` |

### 3.1. (Қосымша) Host JNI көпірін тексеру

Толық Android NDK жинауынан бұрын JNI байланысын 10 секундта тексеріп алуға болады:

```powershell
.\scripts\check-jni.ps1 -JavaHome "D:\Projects\PET\bomberman\.tools\jdk\jdk-21.0.13.1+2"
```

Сәтті нәтиже: `JNI smoke: 12 checks passed`.

### 3.2. (Қалауыңызша) Қолданба нұсқасын көтеру

Жаңа релиз екенін телефонда айқын көру үшін `android\app\build.gradle` файлындағы `versionCode` (бүтін сан, +1) және `versionName` мәндерін жаңартыңыз:

```groovy
versionCode 32
versionName '0.11.1-custom'
```

### 3.3. Толық Android APK жинау (Rust логикасы өзгергенде)

```powershell
.\scripts\build-android.ps1 `
  -Sdk "D:\Projects\PET\bomberman\.tools\android-sdk" `
  -JavaHome "D:\Projects\PET\bomberman\.tools\jdk\jdk-21.0.13.1+2"
```

Бұл скрипт не істейді:
1. Rust `snake2048-android` кітапханасын (`--release --locked`, `parallel-search` қосылған) екі архитектураға жинайды:
   - `aarch64-linux-android` → `android\app\src\main\jniLibs\arm64-v8a\libsnake2048_android.so`
   - `armv7-linux-androideabi` → `android\app\src\main\jniLibs\armeabi-v7a\libsnake2048_android.so`
   *(Эмуляторға `x86_64` қажет болса, команда соңына `-Emulator` қосыңыз.)*
2. Gradle арқылы `assembleDebug`, `testDebugUnitTest`, `lintDebug` тексереді.
3. Дайын APK файлын **`dist\android\Snake2048Assistant.apk`** орнына көшіреді.

### 3.4. Жылдам қайта жинау (тек Android Java/UI өзгергенде, Rust өзгермегенде)

Егер `crates/` кодына тиіспей, тек `android\app\src\main\java\...` файлдарын түзеткен болсаңыз, Rust компиляциясын өткізіп жіберіп ~25 секундта жинауға болады:

```powershell
$env:ANDROID_HOME = "D:\Projects\PET\bomberman\.tools\android-sdk"
$env:ANDROID_SDK_ROOT = $env:ANDROID_HOME
$env:JAVA_HOME = "D:\Projects\PET\bomberman\.tools\jdk\jdk-21.0.13.1+2"
$env:PATH = "$env:JAVA_HOME\bin;$env:PATH"

.\android\gradlew.bat -p android --no-daemon assembleDebug testDebugUnitTest lintDebug
Copy-Item -LiteralPath android\app\build\outputs\apk\debug\app-debug.apk -Destination dist\android\Snake2048Assistant.apk
```

### 3.5. Телефонға USB (ADB) арқылы орнату

```powershell
$adb = "D:\Projects\PET\bomberman\.tools\android-sdk\platform-tools\adb.exe"

# 1. Телефонның қосылғанын тексеру ("device" күйінде болуы керек)
& $adb devices

# 2. Калибровка мен баптауларды сақтай отырып жаңартып орнату (-r)
& $adb install -r dist\android\Snake2048Assistant.apk

# 3. Телефонда орнатылған нұсқаны тексеру
& $adb shell "dumpsys package kz.snake2048.assistant | grep -E 'versionCode|versionName|lastUpdateTime'"
```

*(Қаласаңыз, APK файлын телефонға тікелей көшіріп алып, `dist\android\Snake2048Assistant.apk` арқылы қолмен де орнатуға болады.)*

### 3.6. Телефоннан скриншот алу және қате логын қарау (тексеру үшін)

```powershell
$adb = "D:\Projects\PET\bomberman\.tools\android-sdk\platform-tools\adb.exe"

# Қолданбаны ашу
& $adb shell "am start -n kz.snake2048.assistant/.MainActivity"

# Скриншот түсіру (PowerShell ">" орнына adb pull қолданыңыз — PNG бүлінбейді)
& $adb shell "screencap -p /data/local/tmp/screen.png"
& $adb pull /data/local/tmp/screen.png .tools\phone-screen.png
& $adb shell "rm -f /data/local/tmp/screen.png"

# Егер қолданба жабылып қалса, соңғы crash логын көру
& $adb logcat -d -b crash | Select-Object -Last 50
```

---

## 4. Жиі кездесетін мәселелер

| Мәселе | Шешімі |
|---|---|
| `Cannot access 'dist\windows\Snake2048.exe' because it is being used by another process` | Ашық тұрған `Snake2048.exe` терезесін жауып, `.\scripts\build-desktop.ps1 -Release` қайта іске қосыңыз. |
| `dist\windows\Snake2048.exe` уақыт белгісі өзгермегендей көрінеді | Код өзгермегенде Cargo қайта жинамайды, ал `Copy-Item` бастапқы датаны сақтайды. Дәл сәйкестікті `Get-FileHash` арқылы тексеріңіз. |
| `Install Android NDK 26.3.11579264` | `build-android.ps1` іске қосқанда `-Sdk "D:\Projects\PET\bomberman\.tools\android-sdk"` параметрін көрсетіңіз (NDK сол папкада орнатылған). |
| `adb devices` бос немесе `unauthorized` | Телефонда **USB Debugging** қосулы екенін тексеріп, экрандағы рұқсат терезесін растаңыз. |
| Орнатудан кейін Accessibility панелі шықпай қалды | **Settings → Accessibility → 2048 Snake Assistant** тармағын өшіріп-қосыңыз (Android жаңартудан кейін кейде сервисті қайта қосуды сұрайды). |
