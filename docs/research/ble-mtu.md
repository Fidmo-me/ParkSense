<!-- AI-DRAFT: документ подготовлен ИИ-агентом (исследование MTU BLE для пакета 22 байта). Команда обязана перепроверить ссылки и формулировки по первоисточникам и понять их до использования в отчёте или прошивке. Ничего здесь не проверено на железе. -->

# MTU BLE для 22-байтного пакета: ESP-IDF, esp-idf-svc, Web Bluetooth

> AI-DRAFT. Дата проверки: 2026-12-14. Метки: **[НЕ ПРОВЕРЕНО]** - факт не подтверждён первоисточником; **[ТОЛЬКО СНИППЕТ]** - взято из выдачи поисковика, сам источник открыть не удалось; **[ПЕРЕСКАЗ]** - страница открыта инструментом WebFetch, который отдаёт пересказ малой моделью, а не сырой текст (цитаты стоит сверить глазами). Все страницы ниже открывались именно так, поэтому для критичных мест (числа, имена функций) ссылка на файл дана явно.

## 0. Краткий итог

| Вопрос | Ответ | Уверенность |
|---|---|---|
| Сколько байт в уведомлении при MTU 23? | 20 (MTU - 3) | Высокая по смыслу; формулировку в Core Spec не открывали (см. 1.1) |
| Минимальный MTU для 22 байт | 25 | Арифметика (22 + 3) |
| Как задать MTU на ESP32-S3, NimBLE | `ble_att_set_preferred_mtu(uint16_t)`, Kconfig `BT_NIMBLE_ATT_PREFERRED_MTU` (по умолчанию 256), максимум в коде 527 | Высокая (исходники) |
| Как задать MTU на ESP32-S3, Bluedroid | `esp_ble_gatt_set_local_mtu(uint16_t)` до соединения, максимум 517 | Высокая (исходники) |
| Кто инициирует обмен | Обычно центральное устройство (телефон/Chrome); периферии не нужно этого делать | Средняя (см. 1.1) |
| esp-idf-svc 0.54 | В исходниках 0.54.0 на docs.rs есть обёртки обоих стеков; у NimBLE-обёртки есть `set_preferred_mtu`, у Bluedroid-обёртки есть `set_local_mtu` и событие MTU | Средняя ([ПЕРЕСКАЗ], docs.rs не собрал документацию 0.54.0) |
| Chrome на Android | В исходниках Chromium (ветка main) при подключении вызывается `requestMtu(517)` | Высокая для main; **с какой версии Chrome - не установлено** |
| Chrome на десктопе | Спецификация говорит "Exchange MTU и игнорировать ошибки"; фактическое поведение зависит от ОС, официальных данных нет | Низкая |
| API для чтения MTU в Web Bluetooth | Нет (запрос #383 открыт; в 2026 был CL с `getMTU()`, статус не подтверждён) | Средняя |
| Safari/iOS | Web Bluetooth не поддерживается | Высокая |

**Рекомендация:** согласовывать MTU (как решила команда), на периферии выставить предпочтительный MTU явно (рекомендую 128, см. раздел 4), не инициировать обмен с периферии, на обеих сторонах логировать фактический MTU, и иметь запасной режим "разбиение на 2 уведомления", который включается автоматически, если MTU < 25. Проверка на стороне приложения уже есть "бесплатно": `decode` отвергает пакет с длиной не 22 (`WrongLength`), так что усечённое до 20 байт уведомление будет видно как `onInvalid`.

---

## 1. ESP-IDF v5.5: как периферия задаёт MTU

### 1.1 Общие факты про ATT MTU

- Уведомление (ATT Handle Value Notification) состоит из 1 байта опкода и 2 байт handle, поэтому полезная нагрузка = ATT_MTU - 3. Подтверждение: сообщение из руководства TI о том, что уведомления длиннее 20 байт (ATT_MTU-3) усекаются на устройствах без большого MTU [ТОЛЬКО СНИППЕТ] (https://software-dl.ti.com/lprf/simplelink_cc2640r2_latest/docs/ble5stack/ble_user_guide/html/ble-stack-5.x/l2cap.html). Первоисточник (Bluetooth Core Spec, Vol 3, Part F, 3.4.7) **не открывали** [НЕ ПРОВЕРЕНО].
- В документации ESP-IDF прямо сказано: "The size of indication or notification data must be less than or equal to MTU size" (в самой странице MTU-3 не уточняется): https://docs.espressif.com/projects/esp-idf/en/v5.5/esp32s3/api-reference/bluetooth/esp_gatts.html [ПЕРЕСКАЗ]. Формулу MTU-3 берём из пункта выше, а не из страницы Espressif.
- Кто инициирует обмен: по сниппету документации TI, обмен должен выполняться на каждом соединении и инициироваться клиентом (https://software-dl.ti.com/lprf/simplelink_cc2640r2_latest/docs/ble5stack/ble_user_guide/html/ble-stack-5.x/l2cap.html) [ТОЛЬКО СНИППЕТ]. В одном из тредов Nordic DevZone цитируется спецификация 5.2, 3.4.2.1, из которой следует, что запрос может послать и центральное, и периферийное устройство независимо от роли GATT (https://devzone.nordicsemi.com/f/nordic-q-a/61709/mtu-exchange-procedure) [ТОЛЬКО СНИППЕТ]. Эти два утверждения расходятся; **сверить с Core Spec** [НЕ ПРОВЕРЕНО]. Практический вывод от этого не зависит: в нашей схеме телефон - центральное устройство, и Chrome на Android запрашивает MTU сам (раздел 3).
- Итоговый MTU = минимум из того, что предложили обе стороны (в NimBLE это видно в коде: `mtu = min(chan->my_mtu, chan->peer_mtu)`, см. 1.2).

### 1.2 NimBLE (ESP-IDF v5.5)

- Функция: `int ble_att_set_preferred_mtu(uint16_t mtu);`. Заголовок Apache NimBLE: https://raw.githubusercontent.com/apache/mynewt-nimble/master/nimble/host/include/host/ble_att.h
- Реализация: возвращает `BLE_HS_EINVAL`, если `mtu < BLE_ATT_MTU_DFLT` или `mtu > BLE_ATT_MTU_MAX`; сохраняет значение и обновляет `my_mtu` для уже существующих соединений, где MTU ещё не передавался (флаг `BLE_L2CAP_CHAN_F_TXED_MTU` не взведён): https://raw.githubusercontent.com/espressif/esp-nimble/master/nimble/host/src/ble_att.c (ветка master форка Espressif, **не тег v5.5**; совпадение с версией в v5.5 [НЕ ПРОВЕРЕНО]).
- Значения: `BLE_ATT_MTU_DFLT` = 23, `BLE_ATT_MTU_MAX` = 527: https://raw.githubusercontent.com/espressif/esp-nimble/master/nimble/host/include/host/ble_att.h (ветка master).
- Значение по умолчанию задаётся Kconfig: `BT_NIMBLE_ATT_PREFERRED_MTU`, тип int, по умолчанию **256**, справка: "This is the default value of ATT MTU indicated by the device during an ATT MTU exchange. This value can be changed using API ble_att_set_preferred_mtu()": https://raw.githubusercontent.com/espressif/esp-idf/v5.5/components/bt/host/nimble/Kconfig.in. В `ble_att_init()` значение берётся из `MYNEWT_VAL(BLE_ATT_PREFERRED_MTU)` (esp-nimble `ble_att.c`, ссылка выше).
- Инициация с периферии возможна технически: `int ble_gattc_exchange_mtu(uint16_t conn_handle, ble_gatt_mtu_fn *cb, void *cb_arg);` ("Initiates GATT procedure: Exchange MTU"): https://raw.githubusercontent.com/espressif/esp-nimble/master/nimble/host/include/host/ble_gatt.h. Это клиентская процедура GATT; нужна ли она на периферии - см. рекомендацию в разделе 4 (не нужна).
- Узнать итог: событие `BLE_GAP_EVENT_MTU` с полями `conn_handle`, `channel_id`, `value`. Пример ESP-IDF только логирует его: https://raw.githubusercontent.com/espressif/esp-idf/v5.5/examples/bluetooth/nimble/bleprph/main/main.c . Пример `bleprph` **не вызывает** ни `ble_att_set_preferred_mtu`, ни `ble_gattc_exchange_mtu`, то есть работает на значении Kconfig.
- Побочный параметр: `BT_NIMBLE_TRANSPORT_ACL_SIZE` (по умолчанию 255), "максимальный размер данных HCI ACL-пакета" (https://raw.githubusercontent.com/espressif/esp-idf/v5.5/components/bt/host/nimble/Kconfig.in). Как он связан с MTU и сегментацией L2CAP - [НЕ ПРОВЕРЕНО].
- Страница https://docs.espressif.com/projects/esp-idf/en/v5.5/esp32s3/api-reference/bluetooth/nimble/index.html про MTU ничего не говорит и прямо пишет, что API NimBLE не покрывает (отправляет в руководство NimBLE). Поэтому первоисточник по NimBLE API - заголовки выше.

### 1.3 Bluedroid (ESP-IDF v5.5)

- Функция: `esp_err_t esp_ble_gatt_set_local_mtu(uint16_t mtu);`, комментарий в заголовке: "This function is called to set local MTU, the function is called before BLE connection." Источник: https://raw.githubusercontent.com/espressif/esp-idf/v5.5/components/bt/host/bluedroid/api/include/api/esp_gatt_common_api.h
- Константы в том же заголовке: `ESP_GATT_DEF_BLE_MTU_SIZE` = 23, `ESP_GATT_MAX_MTU_SIZE` = 517.
- Функции `esp_ble_gatt_get_local_mtu` в этом заголовке **нет** (не использовать).
- Документация Espressif для клиентской функции `esp_ble_gattc_send_mtu_req`: "You could call `esp_ble_gatt_set_local_mtu` to set the desired MTU size locally before this API. If not set, the GATT channel uses the default MTU size (23 bytes)": https://docs.espressif.com/projects/esp-idf/en/v5.5/esp32s3/api-reference/bluetooth/esp_gattc.html . Это формулировка про клиентскую сторону; по аналогии для сервера без вызова `set_local_mtu` получаем 23, но прямого утверждения для сервера в документации не нашли [НЕ ПРОВЕРЕНО].
- Событие на стороне сервера: `ESP_GATTS_MTU_EVT` - "triggered when the MTU configuration request from the Client is received", параметры: ID соединения и MTU: https://docs.espressif.com/projects/esp-idf/en/v5.5/esp32s3/api-reference/bluetooth/esp_gatts.html [ПЕРЕСКАЗ]. То есть документация Espressif тоже описывает обмен как запрос от клиента (центрального устройства).
- Пример `gatt_server`: вызывает `esp_ble_gatt_set_local_mtu(500)` в `app_main`, в событии `ESP_GATTS_MTU_EVT` логирует и запоминает MTU, при отключении сбрасывает на 23: https://raw.githubusercontent.com/espressif/esp-idf/v5.5/examples/bluetooth/bluedroid/ble/gatt_server/main/gatts_demo.c [ПЕРЕСКАЗ].
- Kconfig-параметра для MTU в `components/bt/host/bluedroid/Kconfig.in` не найдено (единственный MTU-параметр там относится к PBAP-клиенту и к нам не относится): https://raw.githubusercontent.com/espressif/esp-idf/v5.5/components/bt/host/bluedroid/Kconfig.in [ПЕРЕСКАЗ]. Другие Kconfig-файлы Bluedroid не просматривали [НЕ ПРОВЕРЕНО].

### 1.4 Что произойдёт, если отправить 22 байта при MTU 23

Поведение стеков (усечение до 20 байт, ошибка или отказ) в документации ESP-IDF **не найдено** [НЕ ПРОВЕРЕНО]. Для стека TI документация говорит об усечении (см. 1.1). Поэтому на прошивке нужна явная проверка: не отправлять 22 байта, если известный MTU - 3 < 22.

---

## 2. Rust: что есть в esp-idf-svc 0.54

Важно: в этой точке данные разнородны, перепроверить руками (`cargo doc`, исходники в `~/.cargo/registry`).

- Документация docs.rs для 0.54.0 **не собралась** ("docs.rs failed to build esp-idf-svc-0.54.0"), поэтому рендеренных API-страниц нет: https://docs.rs/esp-idf-svc/0.54.0/esp_idf_svc/ [ПЕРЕСКАЗ]. Исходники 0.54.0 открываются: https://docs.rs/crate/esp-idf-svc/0.54.0/source/src/ (список включает `ble.rs`, `bt.rs`, каталоги `ble/` и `bt/`).
- Репозиторий: https://github.com/esp-rs/esp-idf-svc . Страница тегов, полученная через WebFetch, показывает последним тег v0.53.0 и пометку, что репозиторий архивирован владельцем [ПЕРЕСКАЗ]. УТОЧНЕНИЕ оркестратора (2026-12-14, `gh api repos/esp-rs/esp-idf-svc`, `archived=true`, и README старого репозитория): `esp-idf-svc` и `esp-idf-sys` перенесены в монорепозиторий https://github.com/esp-rs/esp-idf (теги вида `esp-idf-svc-vX.Y.Z`), старый репозиторий оставлен только для чтения. Это перенос, а не прекращение разработки; `esp-idf-hal` на момент проверки не архивирован. Версию 0.54.x искать в монорепозитории; тега v0.54.0 на ней нет, прямой запрос `raw.githubusercontent.com/.../v0.54.0/src/lib.rs` вернул 404. Журнал изменений ветки master заканчивается секцией 0.53.0 (2026-09-25), секции 0.54.0 нет: https://raw.githubusercontent.com/esp-rs/esp-idf-svc/master/CHANGELOG.md [ПЕРЕСКАЗ]. Откуда взялась 0.54.0 на docs.rs - не выяснено. **Проверить, какой именно код лежит в нашей `Cargo.lock`** [НЕ ПРОВЕРЕНО].
- Два набора BLE-API (по журналу изменений и исходникам):
  1. **Bluedroid**: модуль `bt` (`bt::ble`, GATT server/client, GAP). Серверный GATT на Bluedroid добавлен в 0.49.0; поддержка Bluetooth больше не за флагом `experimental` с 0.52.0 (CHANGELOG, ссылка выше). Для MTU в исходниках 0.54.0: `pub fn set_local_mtu(mtu: u16) -> Result<(), EspError>` в `src/bt/ble/gatt.rs` с комментарием "This function is called to set local MTU, the function is called before BLE connection" (https://docs.rs/crate/esp-idf-svc/0.54.0/source/src/bt/ble/gatt.rs) [ПЕРЕСКАЗ]; обёртки для получения MTU нет, но есть событие `GattsEvent::Mtu { mtu, .. }`, построенное из `ESP_GATTS_MTU_EVT` (https://docs.rs/crate/esp-idf-svc/0.54.0/source/src/bt/ble/gatt/server.rs) [ПЕРЕСКАЗ]. Пример `bt_gatt_server` запоминает MTU соединения, использует Bluedroid (`esp_idf_bt_bluedroid_enabled`), отправляет **indicate**, а не notify, и требует много памяти (https://raw.githubusercontent.com/esp-rs/esp-idf-svc/master/examples/bt_gatt_server.rs) [ПЕРЕСКАЗ].
  2. **NimBLE**: новый модуль `ble` ("Safe wrapper for the ESP-IDF NimBLE BLE host"), добавлен в 0.53.0 ("type-safe wrappers for the NimBLE ... GAP, GATT Server, GATT Client, L2CAP", CHANGELOG). Для MTU: `pub fn set_preferred_mtu(mtu: u16) -> Result<(), BleError>` ("Set the preferred ATT MTU. Safe to call before or after the host starts") и `pub fn att_mtu(conn_handle: ConnHandle) -> Result<u16, BleError>` ("The negotiated ATT MTU for a connection") в `src/ble/gatt.rs`; в `src/ble/gap.rs` есть вариант события `GapEvent::Mtu { conn_handle, value }` из `BLE_GAP_EVENT_MTU` (https://docs.rs/crate/esp-idf-svc/0.54.0/source/src/ble/gatt.rs , https://docs.rs/crate/esp-idf-svc/0.54.0/source/src/ble/gap.rs) [ПЕРЕСКАЗ]. Свободные это функции или методы типа и их полный путь - [НЕ ПРОВЕРЕНО]. Серверная часть включается cfg `esp_idf_bt_nimble_gatt_server` (https://docs.rs/crate/esp-idf-svc/0.54.0/source/src/ble.rs). Какие `CONFIG_*` нужно поставить в `sdkconfig.defaults`, чтобы собрался именно NimBLE, - [НЕ ПРОВЕРЕНО].
- Функций `exchange_mtu` в обёртке NimBLE не нашли (ответ по `gatt.rs`, [ПЕРЕСКАЗ]) - что согласуется с тем, что периферии инициировать обмен не нужно.
- Список фич на docs.rs не содержит отдельных фич для NimBLE/Bluedroid (https://docs.rs/crate/esp-idf-svc/0.54.0/features): стек выбирается через `sdkconfig`, а не через фичи Cargo [ПЕРЕСКАЗ].
- Альтернативы (**не проверялись**, названия упомянуты только как направления для поиска): крейт `esp32-nimble` (сторонний); прямые вызовы через `esp-idf-sys` (`esp_idf_sys::ble_att_set_preferred_mtu`, `esp_idf_sys::esp_ble_gatt_set_local_mtu` - имена в Rust-биндингах получаются из C-заголовков генератором bindgen, их наличие в сгенерированных биндингах [НЕ ПРОВЕРЕНО]; для вызовов нужен `unsafe`). Какие фичи Bluetooth `esp-idf-sys` включает, зависит от `sdkconfig` [НЕ ПРОВЕРЕНО].
- Для наших двух плат ESP32-S3 по памяти NimBLE выбирать разумнее (Bluedroid в примере описан как "consumes a lot of memory"), но это вывод из одной фразы примера, а не измерение.

---

## 3. Web Bluetooth: что делают браузеры

### 3.1 Спецификация

- В алгоритме `connect()` есть шаг "Use the Exchange MTU procedure to negotiate the largest supported MTU." с указанием игнорировать ошибки; запись значения длиннее 512 байт отклоняется с `InvalidModificationError` (максимальная длина значения атрибута). Источник: https://raw.githubusercontent.com/WebBluetoothCG/web-bluetooth/main/index.bs (читался кусками, [ПЕРЕСКАЗ]; обратите внимание, это текст ветки `main` и обновлённая версия https://webbluetoothcg.github.io/web-bluetooth/ при попытке открытия вернула пустую страницу).
- API для чтения MTU в спецификации нет. Тикет "API which provides the negotiated MTU is required" (#383) открыт с 2018 года: https://github.com/WebBluetoothCG/web-bluetooth/issues/383 [ПЕРЕСКАЗ]. В нём: 2026-06 участник начал CL в Chromium с методом `getMTU()`; **вышло ли это в стабильный Chrome - не установлено** [НЕ ПРОВЕРЕНО]. Надёжно считать, что API нет.

### 3.2 Chrome на Android

- В исходниках Chromium (ветка main), `ChromeBluetoothDevice.java`, при состоянии `STATE_CONNECTED` вызывается `requestMtu(517)` ("Try requesting for a larger ATT MTU so that more information can be exchanged per transmission"); при неудаче вызова сразу идёт `discoverServices()`, а после `onMtuChanged` - тоже `discoverServices()`: https://raw.githubusercontent.com/chromium/chromium/main/device/bluetooth/android/java/src/org/chromium/device/bluetooth/ChromeBluetoothDevice.java [ПЕРЕСКАЗ].
- Это подтверждает сотрудник Chromium (2024-04-25): "we've changed Web Bluetooth behavior on Android (only) so that a larger ATT MTU is requested. But there's no API to request/change MTU yet." (https://github.com/WebBluetoothCG/web-bluetooth/issues/383 , копия в архиве списка: https://lists.w3.org/Archives/Public/public-web-bluetooth-log/2024Apr/0028.html) [ПЕРЕСКАЗ].
- Итоговый MTU = min(517, значение периферии). С NimBLE по умолчанию это 256 (если не менять Kconfig), с Bluedroid без `set_local_mtu` - вероятно 23 [НЕ ПРОВЕРЕНО для сервера], поэтому **на Bluedroid вызов `esp_ble_gatt_set_local_mtu` обязателен**.
- Версия Chrome, с которой это включено, в источниках не указана [НЕ ПРОВЕРЕНО]. Проверять на реальном телефоне (раздел 5). Реакция Android на запрос и поведение на разных версиях Android также не проверялись.

### 3.3 Chrome на десктопе (Windows, macOS, Linux)

- Официальных данных о MTU нет. Страница Chrome "Communicate with Bluetooth devices over JavaScript" (https://developer.chrome.com/docs/capabilities/bluetooth.md.txt) про MTU не пишет; документ о статусе реализации (https://raw.githubusercontent.com/whatwg/bluetooth/main/implementation-status.md) тоже не упоминает MTU или Exchange MTU [ПЕРЕСКАЗ].
- Из тикета #383 (отчёты пользователей, **не официальные**): Chrome и Edge работали с MTU до 104 на macOS (2020-11-23) [ПЕРЕСКАЗ]; в другом комментарии того же автора - до 140 на macOS и до 517 на Windows 10+ (https://lists.w3.org/Archives/Public/public-web-bluetooth-log/2020Nov/0014.html) [ПЕРЕСКАЗ]; в 2026 участник сообщил о 512 на Windows, Linux и Android, неясно - стандартным ли Chrome. Числа противоречат друг другу; не опираться.
- В обсуждении #383 (2021) указано, что на Windows и macOS MTU в основном определяет ОС, а в Linux/ChromeOS BlueZ даёт значение по характеристикам (https://lists.w3.org/Archives/Public/public-web-bluetooth-log/2021Nov/0037.html) [ПЕРЕСКАЗ]. Это мнение участника, а не документация.
- Для соревнования важен только факт: на десктопе нужно проверить MTU эмпирически (см. раздел 5), а запасной режим держать включённым по результату измерения.

### 3.4 Максимальная длина значения

- Спецификация ограничивает запись 512 байтами (см. 3.1). Для уведомлений практический предел сверху - MTU - 3, то есть при 517 это 514, но сам атрибут ограничен 512 байтами (ESP: `ESP_GATT_MAX_ATTR_LEN` = 517 в Bluedroid, https://raw.githubusercontent.com/espressif/esp-idf/v5.5/components/bt/host/bluedroid/api/include/api/esp_gatt_defs.h [ПЕРЕСКАЗ]; различие 512/517 не проверяли). Нам хватает 22 байт, этот предел не важен.

### 3.5 Safari и iOS

- Web Bluetooth в Safari/iOS не поддерживается: документ о статусе реализации сообщает про Safari "Not supported and no plan to support it in the near future" и упоминает расширение iOSWebBLE как полифил (https://raw.githubusercontent.com/whatwg/bluetooth/main/implementation-status.md [ПЕРЕСКАЗ]). Поисковая выдача caniuse показывает iOS Safari как "Not supported" для всех версий (https://caniuse.com/web-bluetooth) [ТОЛЬКО СНИППЕТ]. Страницу caniuse напрямую не читали (динамическая).
- Сторонние браузеры для iOS (Bluefy, WebBLE) упомянуты в выдаче, их поведение по MTU **не изучали** [НЕ ПРОВЕРЕНО].
- Вывод: PWA с BLE рассчитано на Chrome на Android (основной сценарий) и на десктопный Chrome. Для iPhone потребуется отдельное решение (не в рамках этого документа).

---

## 4. Рекомендуемый дизайн

### 4.1 Основной режим: один пакет 22 байта в одном уведомлении

1. **Прошивка (периферия)**
   - NimBLE: перед стартом рекламы вызвать `ble_att_set_preferred_mtu(128)` (или `gatt::set_preferred_mtu(128)` из обёртки esp-idf-svc). Bluedroid: `esp_ble_gatt_set_local_mtu(128)` до подключения.
   - **Почему 128 (суждение, а не результат измерений):** нужно как минимум 25; всё, что больше 25, для 22-байтного пакета ничего не добавляет; большие значения не нужны, но Chrome на Android всё равно запросит 517 и получит min(517, наше значение). Значение выбрано с запасом на будущее расширение формата (версия протокола 1 фиксирована в `firmware/core/PROTOCOL.md`). Если не хотеть задавать явно: в NimBLE значение по Kconfig 256, и оно подойдёт; в Bluedroid явный вызов обязателен.
   - Не вызывать `ble_gattc_exchange_mtu` и `esp_ble_gattc_send_mtu_req` на периферии: обмен нужен центральному устройству (Chrome делает это сам), а у периферии получится только лишний запрос, который по нашему пониманию спецификации выдаёт клиент [НЕ ПРОВЕРЕНО по Core Spec].
   - Запоминать MTU из `BLE_GAP_EVENT_MTU` / `ESP_GATTS_MTU_EVT` (или читать `att_mtu(conn_handle)`), сбрасывать на 23 при разрыве (как в примере `gatts_demo.c`).
   - Перед отправкой: если `mtu - 3 >= 22` - слать 22 байта; иначе - запасной режим (4.2). Логировать значение MTU и выбранный режим.
   - Для потока использовать **notify**, а не indicate: indicate требует подтверждения от клиента (в примере esp-idf-svc `bt_gatt_server` код ждёт `Confirm`), что замедляет передачу.
2. **Приложение (PWA)**
   - Прямой проверки MTU в Web Bluetooth нет (3.1). Косвенная проверка уже встроена: `decode()` в `app/src/proto.ts` отвергает пакет, длина которого не 22, и `connectBle` передаёт ошибку в `onInvalid`. Достаточно в `onInvalid` считать длины и показывать пользователю диагностику ("получено 20 байт - MTU слишком мал").
   - Если в будущем стабильный Chrome получит `getMTU()` (3.1, [НЕ ПРОВЕРЕНО]), использовать его только как дополнительную диагностику, а не как условие работы.

### 4.2 Запасной режим при MTU < 25: два уведомления с 1-байтовым заголовком

Формат фрагмента: 1 байт заголовка + данные. Для MTU 23 (20 байт полезной нагрузки): фрагмент 0 - `0x00` + первые 19 байт пакета (всего 20 байт), фрагмент 1 - `0x01` + последние 3 байта (всего 4 байта). Приложение различает режимы по длине уведомления: целый пакет всегда 22 байта, фрагменты - 20 и 4 байта, поэтому путаницы нет и менять формат пакета (CRC и т. д.) не нужно. Собранные 22 байта идут в тот же `decode`.

Плюсы: работает при любом MTU 23+, не требует новых API. Минусы: (а) приложение должно хранить состояние сборки и сбрасывать его при потере фрагмента, иначе первый фрагмент соседнего пакета склеится не с тем; (б) удваивается число уведомлений и нагрузка на радиоканал и на энергопотребление; (в) прошивка и приложение получают вторую ветку кода, которую надо тестировать (golden-векторы в `PROTOCOL.md` стоит дополнить векторами фрагментации); (г) порядок доставки фрагментов нужно проверить на железе - с источником по порядку уведомлений в одном ATT-канале мы не работали [НЕ ПРОВЕРЕНО].

### 4.3 Другой запасной вариант: чтение READ вместо уведомлений

- При MTU 23 ответ на ATT Read Request несёт до MTU - 1 = 22 байт, то есть **22-байтный пакет помещается целиком даже при MTU 23**. Основание: в примере `gatts_demo.c` обработчик чтения вычитает 1 из MTU ("subtracting 1 for the ATT header", [ПЕРЕСКАЗ] https://raw.githubusercontent.com/espressif/esp-idf/v5.5/examples/bluetooth/bluedroid/ble/gatt_server/main/gatts_demo.c); по Core Spec не сверяли [НЕ ПРОВЕРЕНО].
- Длинные чтения (Read Blob) нужны только для значений длиннее MTU - 1; в спецификации Web Bluetooth для характеристик отдельно подпроцедуры Long не упомянуты (для дескрипторов упомянуты), как Chrome это реализует на разных ОС - [НЕ ПРОВЕРЕНО].
- Минусы: чтение - это опрос (приложение само решает, когда читать), нет push; задержка и энергопотребление выше; события (падение, застывание) можно пропустить между опросами. Подходит для разового чтения последнего события или журнала, **не** для основного потока. Как запасной вариант для потока не рекомендую.

### 4.4 Что не проверено и решается тестом

- Запрашивает ли ваш Chrome на вашем телефоне MTU и какой получится итог при выбранном значении на периферии.
- Что делает выбранный стек при попытке отправить 22 байта при MTU 23 (1.4).
- Как ведёт себя Chrome на десктопе (Windows/macOS/Linux) на вашем адаптере.

---

## 5. Короткая процедура проверки на телефоне

Оборудование: плата ESP32-S3 с прошивкой, Android-телефон с Chrome и приложением nRF Connect for Mobile, ПК для просмотра логов (UART/`idf.py monitor`).

1. Прошивка выводит в лог: при старте - выбранный предпочтительный MTU; в событии MTU - `conn_handle` и `mtu`; перед каждой отправкой - режим (целый пакет или фрагменты) и длина. Если события MTU нет за 5 секунд после подключения, логировать "MTU остался по умолчанию (23)".
2. **nRF Connect:** подключиться к плате, найти наш сервис, включить уведомления на характеристике. Посмотреть итоговый MTU в приложении (в интерфейсе есть запрос MTU, точное название пункта меню [НЕ ПРОВЕРЕНО]) и записать значение рядом с логом прошивки. Нужно, чтобы значение в приложении и в логе прошивки совпали. Это проверяет прошивку, но **не доказывает, что Chrome получит то же**: nRF Connect - другой клиент, у него свой запрос MTU [НЕ ПРОВЕРЕНО по источнику].
3. **Chrome (главный тест):** открыть PWA, подключиться, принять не менее 100 пакетов. Записать: версию Chrome, модель телефона и версию Android, MTU из лога прошивки, число принятых пакетов, число `onInvalid` и длины неверных уведомлений. Ожидание при хорошем MTU: все уведомления по 22 байта, 0 ошибок длины. Если приходят уведомления по 20 байт - MTU остался 23, значит включать запасной режим (4.2) или чинить настройку.
4. Для отладки PWA на телефоне можно подключить DevTools через удалённую отладку Chrome (`chrome://inspect`); подробности и пошаговая инструкция - [НЕ ПРОВЕРЕНО] (источник не открывали). При необходимости можно снять Bluetooth HCI snoop log на Android и открыть в Wireshark, чтобы увидеть ATT Exchange MTU Request/Response [НЕ ПРОВЕРЕНО по источнику].
5. Повторить на десктопном Chrome (Windows, при возможности macOS/Linux): те же 100 пакетов и таблица результатов. Результат записать в `docs/` (какая версия ОС/Chrome дала какой MTU), потому что открытых данных на эту тему нет (3.3).
6. Проверка запасного режима: принудительно (флагом сборки прошивки) выставить режим фрагментации и убедиться, что приложение собирает пакеты, проходит `decode` и сбрасывает недособранный пакет при потере фрагмента.

---

## 6. Что осталось непроверенным (сводка)

1. Core Spec (Vol 3, Part F): формулировка про MTU - 3, кто инициирует обмен, сколько раз за соединение.
2. С какой версии Chrome на Android включён запрос MTU 517 и работает ли он на конкретных версиях Android.
3. Поведение Chrome на Windows/macOS/Linux по MTU (есть только отчёты пользователей, противоречивые).
4. Вышел ли в стабильный Chrome `getMTU()`.
5. Откуда в docs.rs версия esp-idf-svc 0.54.0, если тегов и журнала изменений 0.54.0 на GitHub нет; точные пути/формы `set_preferred_mtu`, `att_mtu`, `set_local_mtu` (свободные функции или методы), `sdkconfig` для сборки именно NimBLE.
6. Совпадает ли код NimBLE (`BLE_ATT_MTU_MAX` = 527) в ESP-IDF v5.5 с веткой master форка esp-nimble.
7. Значение MTU по умолчанию у Bluedroid-сервера без вызова `esp_ble_gatt_set_local_mtu` и поведение обоих стеков при отправке уведомления длиннее MTU - 3.
8. Порядок доставки фрагментов (запасной режим) и работа Read Blob в Chrome.
9. Крейт `esp32-nimble` и прямые биндинги `esp-idf-sys` (имена и фичи).
10. Работа в Safari/iOS через сторонние браузеры (Bluefy и др.).
11. Пункты интерфейса nRF Connect, инструкции по `chrome://inspect` и HCI snoop log.

## Источники

- ESP-IDF v5.5, GATT server: https://docs.espressif.com/projects/esp-idf/en/v5.5/esp32s3/api-reference/bluetooth/esp_gatts.html
- ESP-IDF v5.5, GATT client: https://docs.espressif.com/projects/esp-idf/en/v5.5/esp32s3/api-reference/bluetooth/esp_gattc.html
- ESP-IDF v5.5, NimBLE: https://docs.espressif.com/projects/esp-idf/en/v5.5/esp32s3/api-reference/bluetooth/nimble/index.html
- `esp_gatt_common_api.h`: https://raw.githubusercontent.com/espressif/esp-idf/v5.5/components/bt/host/bluedroid/api/include/api/esp_gatt_common_api.h
- `esp_gatt_defs.h`: https://raw.githubusercontent.com/espressif/esp-idf/v5.5/components/bt/host/bluedroid/api/include/api/esp_gatt_defs.h
- Kconfig NimBLE: https://raw.githubusercontent.com/espressif/esp-idf/v5.5/components/bt/host/nimble/Kconfig.in
- Kconfig Bluedroid: https://raw.githubusercontent.com/espressif/esp-idf/v5.5/components/bt/host/bluedroid/Kconfig.in
- Примеры ESP-IDF: https://raw.githubusercontent.com/espressif/esp-idf/v5.5/examples/bluetooth/nimble/bleprph/main/main.c , https://raw.githubusercontent.com/espressif/esp-idf/v5.5/examples/bluetooth/bluedroid/ble/gatt_server/main/gatts_demo.c
- esp-nimble: https://raw.githubusercontent.com/espressif/esp-nimble/master/nimble/host/include/host/ble_att.h , https://raw.githubusercontent.com/espressif/esp-nimble/master/nimble/host/src/ble_att.c , https://raw.githubusercontent.com/espressif/esp-nimble/master/nimble/host/include/host/ble_gatt.h
- Apache NimBLE: https://raw.githubusercontent.com/apache/mynewt-nimble/master/nimble/host/include/host/ble_att.h
- esp-idf-svc: https://github.com/esp-rs/esp-idf-svc , https://raw.githubusercontent.com/esp-rs/esp-idf-svc/master/CHANGELOG.md , https://docs.rs/crate/esp-idf-svc/0.54.0/source/src/ , https://docs.rs/crate/esp-idf-svc/0.54.0/features
- Web Bluetooth: https://raw.githubusercontent.com/WebBluetoothCG/web-bluetooth/main/index.bs , https://github.com/WebBluetoothCG/web-bluetooth/issues/383 , https://raw.githubusercontent.com/whatwg/bluetooth/main/implementation-status.md , https://developer.chrome.com/docs/capabilities/bluetooth.md.txt
- Chromium: https://raw.githubusercontent.com/chromium/chromium/main/device/bluetooth/android/java/src/org/chromium/device/bluetooth/ChromeBluetoothDevice.java
- Архив списка рассылки Web Bluetooth: https://lists.w3.org/Archives/Public/public-web-bluetooth-log/2024Apr/0028.html , https://lists.w3.org/Archives/Public/public-web-bluetooth-log/2021Nov/0037.html , https://lists.w3.org/Archives/Public/public-web-bluetooth-log/2020Nov/0014.html
- Сниппеты: https://software-dl.ti.com/lprf/simplelink_cc2640r2_latest/docs/ble5stack/ble_user_guide/html/ble-stack-5.x/l2cap.html , https://devzone.nordicsemi.com/f/nordic-q-a/61709/mtu-exchange-procedure , https://caniuse.com/web-bluetooth
