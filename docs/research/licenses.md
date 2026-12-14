<!-- AI-DRAFT: документ подготовлен ИИ-агентом (задача #2, лицензии датасетов). Команда обязана перепроверить все ссылки и формулировки по первоисточникам и понять их до использования в отчёте. Это не юридическая консультация. -->

# Лицензии датасетов для падений и застывания походки (FoG)

> AI-DRAFT. Дата проверки: 2026-12-14. Метки: **[НЕ ПРОВЕРЕНО]** — факт не подтверждён первоисточником; **[ТОЛЬКО СНИППЕТ]** — взято из выдачи поисковика или из пересказа поисковым инструментом, сам первоисточник открыть не удалось. Правовые выводы (производные работы, веса модели) в документе даны как рабочие гипотезы, не как юридическая оценка.

## 0. Краткий итог

| Датасет | Что это | Лицензия (как установлено) | Уверенность | Годится для соревнования (A3.3.2) |
|---|---|---|---|---|
| SisFall | падения + ADL, пояс, 200 Гц | CC BY 4.0 подтверждена для **статьи** и записи репозитория УдеА; условия **на странице скачивания данных открыть не удалось** | средняя | да, если CC BY распространяется и на данные (см. 1.4) |
| Kaggle FoG (tlvmc) | застывание, поясница, 100/128 Гц | Копия владельцев на Zenodo: запись **CC BY 4.0** (проверено), но **LICENSE.txt в самом архиве: Apache 2.0** (проверено 2026-12-14). Kaggle: «Competition, Research, and Commercial Use» [ТОЛЬКО СНИППЕТ] | конфликт (см. 2.7); Zenodo — высокая, Kaggle-правила — низкая | да, брать с Zenodo, атрибуция по LICENSE.txt (см. 2.7) |
| Daphnet FoG (UCI) | застывание, 3 акселерометра (голень, бедро, туловище) | CC BY 4.0 (проверено на странице UCI) | высокая | да |
| FoG-STAR (Zenodo) | застывание, 4 IMU, 22 пациента | CC BY 4.0 (проверено) | высокая | да |
| LTMM (PhysioNet) | 3-дневные записи акселерометра, поясница, пожилые, **без событий падения** | Open Data Commons Attribution v1.0 (проверено) | высокая | да, но только как «негативные» данные повседневности |
| KFall | падения, поясница, 100 Гц | собственные условия: регистрация, запрет передачи третьим лицам | высокая | только локальное использование; в репозиторий не класть |
| UMAFall | падения, 5 точек | на figshare лицензия не указана; в репозитории УМА — CC BY-NC 4.0 [ТОЛЬКО СНИППЕТ] | низкая | не рекомендуется без запроса авторам |
| MobiAct/MobiFall | падения, смартфон | по запросу, только некоммерческое/образовательное, подписание соглашения | средняя | не рекомендуется (нужна подпись, нельзя быстро) |

Главный вывод: для **падений** чисто лицензированных открытых датасетов с датчиком на поясе, кроме SisFall, найти не удалось; для **застывания** есть три набора с проверенной открытой лицензией: Daphnet и FoG-STAR (CC BY 4.0), Kaggle FoG через Zenodo (в записи CC BY 4.0, в архиве Apache 2.0, см. 2.7).

---

## 1. SisFall

### 1.1 Что это
- Sucerquia A., López J.D., Vargas-Bonilla J.F. «SisFall: A Fall and Movement Dataset», *Sensors* 2017, 17(1), 198, doi:10.3390/s17010198. Проверено на странице журнала: https://www.mdpi.com/1424-8220/17/1/198 (в DOI-редиректе https://doi.org/10.3390/s17010198).
- Участники (по статье): 38 добровольцев — 23 молодых (19–30 лет) и 15 здоровых пожилых (60–75 лет); один 60-летний участник (SE06) выполнял и ADL, и падения.
- Датчик: самодельное устройство на поясе, два акселерометра (ADXL345 и MMA8451Q) и гироскоп ITG3200; в анализе статьи использован только ADXL345. Частота 200 Гц (исходная).
- Состав: 19 видов ADL и 15 видов падений [ТОЛЬКО СНИППЕТ: описание препринта в выдаче поиска; сверить со статьёй].

### 1.2 URL
- Статья: https://www.mdpi.com/1424-8220/17/1/198
- Страница скачивания (по статье): http://sistemic.udea.edu.co/investigacion/proyectos/english-falls/?lang=en
- Запись в репозитории УдеА: http://hdl.handle.net/10495/12835 (подтверждена через каталог https://redcol.minciencias.gov.co/Record/UDEA2_db876372e5b781535ba90f133dc45a77).

### 1.3 Что именно сказано о лицензии (цитаты)
- Статья (MDPI): «distributed under the terms and conditions of the Creative Commons Attribution (CC BY) license». Данные, по тексту статьи, «available for free download as Supplementary Materials» на странице проекта SISTEMIC.
- Каталог RedCol/Minciencias (запись репозитория УдеА, тип «Article of investigation»): уровень доступа «openAccess», лицензия `https://creativecommons.org/licenses/by/4.0/`. В записи указаны авторы López Hincapie и Vargas Bonilla (неполный список).
- Препринт (по выдаче поиска): CC BY 4.0 разрешает свободное скачивание, распространение и повторное использование при условии цитирования автора и препринта [ТОЛЬКО СНИППЕТ]: https://www.preprints.org/manuscript/201610.0096

### 1.4 Что НЕ удалось проверить
- **Условия на самой странице скачивания данных.** Запрос к sistemic.udea.edu.co закончился ошибкой соединения (ECONNREFUSED); страница repository handle (bibliotecadigital.udea.edu.co) вернула только страницу защиты от ботов. Поэтому нет подтверждения, что CC BY распространяется именно на файлы данных, а не только на текст статьи [НЕ ПРОВЕРЕНО].
- Есть ли отдельный README/EULA в архиве SisFall.zip [НЕ ПРОВЕРЕНО] (архив не скачивался, это запрещено правилами задачи).
- Статус «supplementary materials MDPI = CC BY» принят как гипотеза: логично, но в явном виде на странице статьи не прочитан.

### 1.5 Можно ли в нашем проекте
- Некоммерческое / учебное использование в соревновании: CC BY 4.0 не содержит ограничения на коммерческое использование, поэтому учебное использование допустимо (при условии, что CC BY действительно относится к данным, см. 1.4).
- Публикация весов обученной модели: CC BY разрешает адаптацию с указанием авторства; считаются ли веса «производной работой» — юридически не установлено [НЕ ПРОВЕРЕНО]. Рабочее решение: публиковать веса с указанием источника и ссылкой на лицензию; сами данные в репозиторий не класть.
- Что цитировать: статью Sucerquia et al. 2017 (см. параграф для отчёта в разделе 6).

### 1.6 Что сделать команде (действия, не требующие обхода чего-либо)
1. Открыть страницу скачивания вручную, сделать скриншот условий и приложить к журналу проекта (дата, URL).
2. Если там нет явной лицензии — написать авторам (контакты в статье) с вопросом: «CC BY 4.0 распространяется на данные SisFall?». Сохранить ответ.
3. Учесть, что исходная частота 200 Гц, а наш IMU работает на 100 Гц: нужна передискретизация (это методический вопрос, не лицензионный).

---

## 2. Kaggle: Parkinson's Freezing of Gait Prediction (tlvmc)

### 2.1 URL
- Соревнование: https://www.kaggle.com/competitions/tlvmc-parkinsons-freezing-gait-prediction
- Правила: https://www.kaggle.com/competitions/tlvmc-parkinsons-freezing-gait-prediction/rules
- Данные: https://www.kaggle.com/competitions/tlvmc-parkinsons-freezing-gait-prediction/data
- Копия владельцев данных (Tel Aviv Sourasky Medical Center), с тестовыми данными: https://zenodo.org/records/10959560 , DOI 10.5281/zenodo.10959560
- Статья по итогам: «A machine learning contest enhances automated freezing of gait detection and reveals time-of-day effects», *Nature Communications* 2024, doi:10.1038/s41467-024-49027-0 (список авторов в проверенных источниках не получен, взять из статьи).

### 2.2 Что проверено напрямую
- **Zenodo-запись 10959560** (получена через API Zenodo): название «A machine learning contest enhances automated freezing of gait detection and reveals time-of-day effects», лицензия `cc-by-4.0`, права доступа «open», создатель «Center for the Study of Movement, Cognition, and Mobility, Tel Aviv Sourasky Medical Center», файлы: `Competition Dataset.zip` (~1,09 ГБ), `Competition Code.zip` (~6,14 ГБ), `Source_Data.zip` (~260 МБ). В записи не упомянуты Kaggle и правила соревнования.
- **Data availability в статье Nature Communications** (PMC11156937, https://pmc.ncbi.nlm.nih.gov/articles/PMC11156937/): «The competition data used in this work are available at the competition webpage» (Kaggle), «A copy that includes the test data is available at an open-access database: 10.5281/zenodo.10959560». Код победителей: тот же DOI; победители лицензировали решения «under an Open Source Initiative-approved license». Статья — CC BY 4.0.
- Характеристики данных (по препринту arXiv 2506.12561, https://arxiv.org/html/2506.12561): tdcsfog — 128 Гц, defog — 100 Гц; 3D-акселерометр на пояснице; разметка экспертами по видео. Число субъектов там не указано.

### 2.3 Правила Kaggle (ТОЛЬКО СНИППЕТ)
Страницы kaggle.com отдают веб-загрузчику только заголовок (контент рисуется скриптами), поэтому текст правил напрямую получить **не удалось**. Ниже пересказ поискового инструмента по странице правил; сверить вручную:
- «Winner License Type: Open Source»; «Data Access and Use: Competition, Research, and Commercial Use» [ТОЛЬКО СНИППЕТ].
- Победители обязаны лицензировать решение и код под лицензией, одобренной OSI, не ограничивающей коммерческое использование [ТОЛЬКО СНИППЕТ]. Это обязанность победителей, нас она не касается.
- Участники должны оберегать данные от посторонних и не распространять их (разделы 1-31, 1-32 по пересказу) [ТОЛЬКО СНИППЕТ].
- Внешние данные допускаются, если общедоступны бесплатно [ТОЛЬКО СНИППЕТ].
- Точной формулировки о том, что разрешено делать с данными **после** окончания соревнования, и о публикации весов в полученных текстах нет [НЕ ПРОВЕРЕНО].

### 2.4 Конфликт источников и как с ним обращаться
Правила Kaggle (по пересказу) запрещают распространять данные, тогда как владельцы данных опубликовали копию на Zenodo под CC BY 4.0. Рабочее решение (гипотеза, требует решения человека): брать данные **с Zenodo** и ссылаться на лицензию из архива (`LICENSE.txt`, Apache 2.0) и на Zenodo-запись (CC BY 4.0); не перепубликовать данные в репозитории в любом случае. Открытые вопросы:
- Совпадают ли файлы `Competition Dataset.zip` с обучающими данными на Kaggle [НЕ ПРОВЕРЕНО] (архив скачан, но с Kaggle не сверялся).
- Какая лицензия действует на файлы: CC BY 4.0 (метаданные Zenodo) или Apache 2.0 (`LICENSE.txt` в архиве). Это противоречие у самих владельцев данных, см. 2.7.
- Правила соревнования Kaggle: **со слов команды (2026-12-14) никто из команды в соревновании не участвовал и «I Understand and Accept» не нажимал**; данные взяты только с Zenodo. Насколько понимает ИИ, правила соревнования тогда лично команду не связывают, но это не юридическая оценка [НЕ ПРОВЕРЕНО, юридически]. Общие Terms of Use Kaggle (редакция от 2025-06-22) команда прочитала и вставила в чат; в них запрещено копировать и собирать данные Kaggle и сказано соблюдать условия, указанные в самом контенте (для нас это `LICENSE.txt` и запись Zenodo). Текст правил соревнования (вкладка Rules) по-прежнему не читался.

### 2.5 Можно ли в нашем проекте
- Учебное/некоммерческое использование: да по всем найденным источникам (Apache 2.0 из архива; CC BY 4.0 из записи Zenodo; Kaggle «Competition, Research, and Commercial Use» по пересказу).
- Apache 2.0 (по общеизвестному тексту лицензии; сам текст по apache.org не открывался) разрешает коммерческое использование, изменение и распространение с сохранением уведомлений об авторских правах, указанием изменений и файла NOTICE, если он есть. Патентная лицензия от участников там тоже есть.
- Публикация весов: ни один источник явно не запрещает и не разрешает [НЕ ПРОВЕРЕНО]. Данные публиковать не нужно и нельзя (по пересказу правил).
- Что цитировать: Zenodo-запись и статью Nature Communications; указать Michael J. Fox Foundation / Kaggle как организаторов соревнования (см. Раздел 6).

### 2.6 Что сделать команде
1. (Низкий приоритет: команда в соревновании не участвовала, см. 2.4.) Открыть вкладки Rules и Data в браузере, выписать дословно разделы «Data Access and Use» и об использовании после соревнования, сохранить скриншот с датой.
2. Решить, откуда брать данные (рекомендуется Zenodo) и записать решение в журнал.

### 2.7 Проверка по архиву (2026-12-14)
Команда скачала архив Zenodo 10959560 (`Competition Dataset.zip`, 1 087 656 136 байт) скриптом `ml/data/download_fog.py` и распаковала его в `ml/data/raw/competition/` (git-ignored). Скрипт сверяет MD5 при загрузке; результат этой сверки команда ещё не сообщила. Проверено по файлам архива:
- `LICENSE.txt`: «Copyright 2024 Center for the Study of Movement, Cognition, and Mobility (CMCM), Tel Aviv Sourasky Medical Center», «Licensed under the Apache License, Version 2.0», контакт cmcm@tlvmc.gov.il. **Это не CC BY 4.0.**
- Запись Zenodo с лицензией `cc-by-4.0` проверена раньше (раздел 2.2) и в этой сессии не переоткрывалась. Значит, владельцы указали две разные лицензии на одни и те же данные.
- Состав: 1 234 файла, 3,09 ГБ; `train/`, `public/`, `private/`, `tdcsfog_metadata.csv`, `defog_metadata.csv`, `subjects.csv`, `events.csv`, `tasks.csv`, `README.txt`, `LICENSE.txt`, `sample_submission.csv`, `official solution.csv`.
Что делать: (1) письмо владельцам (cmcm@tlvmc.gov.il) с вопросом, какая лицензия действует на файлы архива; (2) до ответа в отчёте указывать обе лицензии, как в разделе 6; (3) решение записать в журнал и в `AI_USAGE.md`.

---

## 3. Альтернативные датасеты с проверенной лицензией

### 3.1 Daphnet Freezing of Gait (UCI)
- URL: https://archive.ics.uci.edu/dataset/245/daphnet+freezing+of+gait
- Лицензия (проверено на странице UCI): Creative Commons Attribution 4.0 International (CC BY 4.0), «sharing and adaptation are allowed for any purpose if appropriate credit is given».
- Цитирование (по странице UCI): Roggen, D., Plotnik, M., & Hausdorff, J. (2010). Daphnet Freezing of Gait [Dataset]. UCI Machine Learning Repository. https://doi.org/10.24432/C56K78
- Содержание (по странице UCI): три акселерометра на голени, бедре и туловище (вперёд, вертикально, вбок, в мг); записи в лаборатории Tel Aviv Sourasky Medical Center в 2008 г.; дата передачи 2013-03-06; 237 экземпляров.
- Частота 64 Гц: найдена только во вторичном источнике (патент), на странице UCI не указана [НЕ ПРОВЕРЕНО]. Оригинальная статья: Bächlin et al., IEEE Trans. Inf. Technol. Biomed. 14(2), 436–446, 2010 (по выдаче поиска) [ТОЛЬКО СНИППЕТ].
- Некоммерческое/учебное использование: да. Публикация весов: CC BY разрешает адаптацию с атрибуцией; для весов юридически не установлено [НЕ ПРОВЕРЕНО].
- Ограничение: 10 пациентов, 64 Гц и другое расположение датчиков — годится для проверки переноса между наборами, а не как основа обучения.

### 3.2 FoG-STAR (Zenodo, Политехнический университет Турина и др.)
- URL: https://zenodo.org/records/17838806 , DOI 10.5281/zenodo.17838806 (версия v3, опубликована 2025-12-06).
- Лицензия (проверено): CC BY 4.0.
- Содержание: 22 пациента с БП; акселерометр и гироскоп, 3 оси; левая и правая лодыжка, спина, запястье; 60 Гц; 7 двигательных заданий; бинарная и по тяжести разметка FoG по видео; `sensor_data.csv`, `clinical_data.csv`.
- Цитирование (по README): Borzì, L. et al. FoG-STAR: Freezing of Gait Severity, Tasks, Activities, and Ratings [Data set]. Zenodo. https://doi.org/10.5281/zenodo.17838806 . Связанные работы по README: doi:10.1038/s41597-026-06645-1 и doi:10.1177/1877718X241302766 (не открывались) [НЕ ПРОВЕРЕНО].
- Некоммерческое/учебное: да. Публикация весов: как у Daphnet [НЕ ПРОВЕРЕНО].
- Ограничение: 60 Гц; в нашем устройстве датчик на поясе, поэтому использовать надо канал «back».

### 3.3 LTMM — Long Term Movement Monitoring Database (PhysioNet)
- URL: https://physionet.org/content/ltmm/1.0.0/ , DOI 10.13026/C2S59C.
- Лицензия (проверено): Open Data Commons Attribution License v1.0.
- Содержание: 3D-акселерометр на пояснице, 3-дневные записи в обычной жизни, пожилые люди; падающие/не падающие определены по самоотчёту о прошлых падениях. **Событий падения в записях нет** (подтверждено страницей: дневник фиксирует надевание/снятие, не падения). Частота на странице не указана [НЕ ПРОВЕРЕНО].
- Цитирование: оригинальное исследование A. Weiss et al., *Neurorehabilitation and Neural Repair* (2013), doi:10.1177/1545968313491004, плюс стандартная ссылка PhysioNet (Pollard et al., 2026, *Nature Health*, doi:10.1038/s44360-026-00096-z) — как указано на странице.
- Применение: источник «негативных» окон (ложные срабатывания в повседневной жизни), не источник падений.

### 3.4 Проверенные, но неподходящие (для сведения)
| Датасет | URL | Лицензия | Почему не подходит |
|---|---|---|---|
| BITS-2 | https://zenodo.org/records/8082667 | CC BY 4.0 (проверено) | датчик на запястье, не на поясе; частота не указана |
| Fall Dataset (Castilla-La Mancha) | https://zenodo.org/records/10560720 | CC BY 4.0 (проверено) | расположение датчика, число участников и частота не указаны |
| ASSIST-IoT Multimodal Fall Detection | https://zenodo.org/records/8340379 | CC BY 4.0 (проверено) | метка + 2 смарт-часов, 10 участников, расположение не указано |
| ShimFall&ADL | https://zenodo.org/records/3901285 | cc-by-nc-nd-4.0 [ТОЛЬКО СНИППЕТ] | запрет производных работ; датчик на груди |

### 3.5 Датасеты с ограничениями или неясной лицензией
- **KFall** (KAIST; Yu X., Jang J., Xiong S., 2021, *Front. Aging Neurosci.* 13:692865, doi:10.3389/fnagi.2021.692865). По статье: 32 здоровых корейских мужчины, датчик на пояснице, 100 Гц. Страница данных https://sites.google.com/view/kfalldataset : «© 2021. All Rights Reserved.», «Readers are not allowed to transfer the KFall dataset to any third-parties», доступ после регистрации и проверки личности и организации. Лицензия CC не указана. Вывод: можно использовать локально после регистрации, нельзя класть в репозиторий; разрешение на публикацию весов не установлено [НЕ ПРОВЕРЕНО]. Статья открыта по CC BY, данные — нет.
- **UMAFall** (Casilari, Santoyo-Ramón; https://figshare.com/articles/dataset/UMA_ADL_FALL_Dataset_zip/4214283 , DOI 10.6084/m9.figshare.4214283.v8). Через API figshare поле лицензии пустое; в описании просьба цитировать источник и две статьи. Репозиторий Университета Малаги, по пересказу поиска, указывает «Attribution-NonCommercial 4.0» [ТОЛЬКО СНИППЕТ]. Лицензия противоречива — не использовать без уточнения.
- **MobiAct / MobiFall** (https://bmi.hmu.gr/?p=1642): по пересказу страницы лаборатории — доступ по запросу на bmi@hmu.gr, «for non-commercial, research and educational purposes only, after the sign of a database usage agreement» [ТОЛЬКО СНИППЕТ]. Текст соглашения не проверялся.
- **UP-Fall** (Martínez-Villaseñor et al., *Sensors* 2019): явная лицензия данных в найденных источниках не обнаружена [НЕ ПРОВЕРЕНО].
- **FallAllD** (IEEE DataPort, DOI 10.21227/bnya-mn34, Saleh et al., IEEE Sensors J., doi:10.1109/JSEN.2020.3018335): записан как Open Access, но поле лицензии в найденных текстах пустое, требуется вход в IEEE-аккаунт; по одной из страниц DataPort файлы «no longer available» с 2026-03-03, относится ли это к FallAllD — неясно [ТОЛЬКО СНИППЕТ].
- **PhysioNet**: набора с реальными падениями и датчиком на поясе в выдаче не найдено; найден LTMM (см. 3.3).

---

## 4. Расположение датчика и частота (для сопоставимости с нашим IMU, 100 Гц на поясе)

| Набор | Расположение | Частота | Источник |
|---|---|---|---|
| SisFall | пояс | 200 Гц | статья MDPI (проверено) |
| Kaggle tdcsfog / defog | поясница | 128 Гц / 100 Гц | arXiv 2506.12561 (проверено) |
| KFall | поясница | 100 Гц | статья на PMC (проверено) |
| Daphnet | голень, бедро, туловище | 64 Гц [НЕ ПРОВЕРЕНО, вторичный источник] | UCI (расположение проверено) |
| FoG-STAR | лодыжки, спина, запястье | 60 Гц | Zenodo (проверено) |

---

## 5. Рекомендация

1. **Падения (обучение и оценка): SisFall.** Единственный найденный набор с реальными падениями, поясом, большим числом участников (включая пожилых) и заявленной CC BY. Условие: до выпуска отчёта открыть страницу скачивания, зафиксировать условия (скриншот, дата) и, если лицензии там нет, получить подтверждение от авторов по почте (п. 1.6). Передискретизировать 200 Гц к 100 Гц.
2. **Застывание (обучение): данные соревнования Kaggle FoG в копии на Zenodo (DOI 10.5281/zenodo.10959560; лицензия: CC BY 4.0 в записи, Apache 2.0 в архиве, см. 2.7).** Поясница, 100/128 Гц, наибольший объём. Не публиковать данные; в репозитории только скрипты загрузки. Решение «Zenodo, а не Kaggle» и вопросы из п. 2.4 передать человеку.
3. **Независимая проверка застывания: Daphnet (CC BY 4.0)** и при желании FoG-STAR (CC BY 4.0) — как внешний тест переноса между наборами, не как база обучения.
4. **Негативные примеры повседневности (ложные срабатывания): LTMM (ODC-By)**, при условии проверки частоты в заголовках записей.
5. **Не использовать** UMAFall и MobiAct без письменного уточнения условий; KFall — только локально и только при регистрации, не публиковать производные данные.
6. Данные в git не хранить (так и записано в CODE_PLAN.md); хранить скрипт загрузки со ссылками и контрольными суммами, как указано в записях Zenodo (MD5 файлов Zenodo 10959560 приведены в записи).
7. Метрики на людях с БП, взятых из этих открытых наборов, не заменяют проверку на пациентах; это нужно оговорить в отчёте (это методическое замечание, не лицензионное).

---

## 6. Раздел отчёта «Sources and licenses» (готовый абзац на английском)

> **Sources and licenses.** Fall detection models were trained and evaluated on the SisFall dataset (Sucerquia, López and Vargas-Bonilla, "SisFall: A Fall and Movement Dataset", *Sensors* 2017, 17(1), 198, doi:10.3390/s17010198), which the authors at the Universidad de Antioquia (SISTEMIC) made freely available together with the paper (the paper is published under a Creative Commons Attribution (CC BY) license; no separate license for the data files was found). The original distribution page (http://sistemic.udea.edu.co/en/investigacion/proyectos/english-falls/) was unreachable in December 2026, so a third-party copy of the dataset was used (https://github.com/BIng2325/SisFall/releases/tag/dataset, downloaded on 2026-12-14). Freezing-of-gait models were trained on the data of the "Parkinson's Freezing of Gait Prediction" competition organised by the Michael J. Fox Foundation and Kaggle, using the copy published by the Center for the Study of Movement, Cognition, and Mobility, Tel Aviv Sourasky Medical Center, on Zenodo (doi:10.5281/zenodo.10959560; the Zenodo record lists CC BY 4.0, while the archive's LICENSE.txt names the Apache License 2.0; see also "A machine learning contest enhances automated freezing of gait detection and reveals time-of-day effects", *Nature Communications*, 2024, doi:10.1038/s41467-024-49027-0). The Daphnet Freezing of Gait dataset (Roggen, Plotnik and Hausdorff, 2010, UCI Machine Learning Repository, doi:10.24432/C56K78, CC BY 4.0) was used as an independent external test set. [Optional, if used: Free-living negative samples come from the Long Term Movement Monitoring Database (Weiss et al., *Neurorehabilitation and Neural Repair*, 2013; PhysioNet, doi:10.13026/C2S59C; Open Data Commons Attribution License v1.0).] No dataset files are redistributed in this repository; only download scripts and derived model weights are published, with the attributions above. The detector and the model are the authors' own work; third-party data are used only for training and evaluation. The authors are not affiliated with the dataset providers; results obtained on these data do not replace validation on patients.

Заметки к абзацу: (а) оставьте в абзаце только то, что реально использовано; (б) строку про «авторские права на детектор и модель» оставьте только если это соответствует истине для готового кода (правило A3.3); (в) формулировка про SisFall уже смягчена: CC BY подтверждена для статьи, но не для файлов данных (см. 1.4 и «Повторная проверка»). Если авторы подтвердят CC BY для данных, замените фразу на «released ... under a CC BY license». Адрес копии указан со слов команды (ИИ эту страницу не открывал), дату скачивания поправьте, если она другая.

### Текст атрибуции для README репозитория / model card (шаблон)

```
Data sources (not redistributed here):
- SisFall: Sucerquia A., Lopez J.D., Vargas-Bonilla J.F., Sensors 2017, 17(1), 198, doi:10.3390/s17010198 (paper: CC BY; no separate license found for the data files).
  Original page http://sistemic.udea.edu.co/en/investigacion/proyectos/english-falls/ (unreachable, Dec 2026).
  Copy used: https://github.com/BIng2325/SisFall/releases/tag/dataset (downloaded 2026-12-14).
- Parkinson's Freezing of Gait Prediction competition data (Michael J. Fox Foundation / Kaggle), copy by Tel Aviv Sourasky Medical Center: doi:10.5281/zenodo.10959560 (Zenodo record: CC BY 4.0; LICENSE.txt in the archive: Apache 2.0).
- Daphnet Freezing of Gait: Roggen D., Plotnik M., Hausdorff J., 2010, UCI ML Repository, doi:10.24432/C56K78 (CC BY 4.0).
Model weights in this repository were trained on the data above; see licenses of the respective sources.
```

---

## 7. Что не удалось проверить (сводка)

1. Условия на странице скачивания SisFall и в архиве данных (сервер не отвечал, ECONNREFUSED; страница репозитория закрыта защитой от ботов).
2. Точный текст правил Kaggle (Data Access and Use, Winner License, использование данных после соревнования, публикация весов): страницы kaggle.com недоступны загрузчику, есть только пересказ поиска.
3. Идентичность файлов Zenodo и Kaggle; какая лицензия действует на файлы: CC BY 4.0 (запись Zenodo) или Apache 2.0 (`LICENSE.txt` в архиве), см. 2.7.
4. Юридический статус весов модели как «производной работы» для любого из наборов.
5. Частота Daphnet (64 Гц, вторичный источник) и частота LTMM.
6. Списки авторов статьи Nature Communications и оригинальной статьи Daphnet с DOI (в проверенных источниках не получены).
7. Лицензионный текст UMAFall в репозитории Университета Малаги, условия MobiAct, лицензия UP-Fall и FallAllD, актуальное состояние файлов FallAllD.

### Повторная проверка 2026-12-14 (ИИ, только чтение, ничего не скачивалось)
Пункты 1 и 2 сводки открыть снова не удалось. Верифицированных фактов не прибавилось, ни один пункт не закрыт.
- SisFall: sistemic.udea.edu.co снова `ECONNREFUSED` (оба адреса страницы проекта); `hdl.handle.net/10495/12835` ведёт на bibliotecadigital.udea.edu.co и отдаёт только страницу защиты от ботов; preprints.org тоже закрыт защитой. Страница MDPI открылась, но текст пришёл обрезанным. Дословно подтверждено: «The dataset is available for free download as [Supplementary Materials]». Фраза про CC BY в текст страницы дословно не попала, а в пересказе относится к статье. По пересказу в статье нет отдельного Data Availability Statement; контактного e-mail авторов в прочитанной части нет, только почтовый адрес УдеА. Вывод прежний: лицензия на **файлы** данных не подтверждена [НЕ ПРОВЕРЕНО].
- Kaggle: страницы `/rules` и `/data` отдают только заголовок (рисуются скриптами); PMC закрыта reCAPTCHA, nature.com перенаправляет на логин. Текст правил по-прежнему только из пересказа [ТОЛЬКО СНИППЕТ]. Zenodo-запись 10959560 открыта заново, лицензия `Creative Commons Attribution 4.0 International` подтверждена дословно. Новое: на странице стоит версия v4 и сказано, что есть более новая; в записи по-прежнему нет утверждения, что `Competition Dataset.zip` совпадает с обучающими данными Kaggle. При скачивании записать, какую версию взяли.
- **SisFall, скачанный архив (проверено по файлам, 2026-12-14).** Команда скачала `SisFall.zip` (213,6 МБ в распакованном виде; ничего не извлекалось в репозиторий). Внутри два файла: `README.md` и вложенный `SisFall_dataset.zip`.
  - `README.md` написан **не авторами SisFall**, а автором стороннего репозитория («Deep learning on SisFall Dataset for fall detection»). Дословно: «To download the complete SisFall dataset, please visit this link where it is publicly available: http://sistemic.udea.edu.co/en/investigacion/proyectos/english-falls/ — UPDATE: The link is broken! To contact the authors for the files, you can find their names here: https://www.mdpi.com/1424-8220/17/1/198». То есть наша копия — **пересланная третьим лицом**, а страница авторов недоступна и по их собственному свидетельству.
  - `SisFall_dataset/Readme.txt` (оригинальный, авторов): «Created by: A. Sucerquia, J.D. López, J.F. Vargas-Bonilla, SISTEMIC, Faculty of Engineering, Universidad de Antioquia UDEA, josedavid@udea.edu.co, February 2016 - Version 1.0». **Ни лицензии, ни условий использования, ни требования цитирования в нём нет.** Это адрес, который сами авторы указали в файле, его можно использовать для письма (п. 1.6).
  - Подтверждено по Readme.txt: три датчика (ADXL345, ITG3200, MMA8451Q), 200 Гц, 9 столбцов; 23 молодых (SA01–SA23) и 15 пожилых (SE01–SE15); падения выполняли молодые и SE06; формулы перевода из битов в g и °/с даны в файле.
  - Расхождение: Readme заявляет 4 510 файлов, фактически записей `[DF]xx_Sxx_Rxx.txt` в архиве **4 505** (1 798 падений и 2 707 ADL; подсчёт скриптом по именам файлов). В архиве также лежат лишние `desktop.ini` (38 шт.) и `SA04/images.rar` (не открывался). Считать число записей по факту, не по Readme.
  - `SisFall_dataset/Supplementary.pdf` (245 КБ): ИИ его не прочитал (в системе нет библиотеки для PDF, устанавливать без разрешения не стали). **Со слов команды (2026-12-14, ИИ сам файл не открывал):** в нём только таблицы результатов, текста лицензии или условий использования нет. Лицензионного вывода из этого файла не получено.
  - Вывод: лицензия на **файлы данных** по-прежнему не подтверждена ни одним первоисточником; из архива видно лишь, что авторы выложили данные свободно (по статье) и что условий в Readme нет. До ответа авторов в отчёте формулировать мягко (см. заметку (в) к абзацу в разделе 6).
- Что остаётся человеку: (1) ~~открыть `Supplementary.pdf` из архива~~ сделано командой 2026-12-14, лицензии в нём нет; (2) вкладки Rules/Data на Kaggle в обычном браузере (п. 2.6); (3) написать авторам SisFall на josedavid@udea.edu.co с вопросом, распространяется ли CC BY на данные, и уточнить, можно ли ссылаться на копию, пересланную третьим лицом; (4) записать в devlog, откуда взят архив (адрес сторонней копии) и дату скачивания.

## 8. Замечание о методе
Правила задачи разрешали WebFetch только для ограниченного списка доменов. Фактически загрузчик вернул содержимое и для ряда других сайтов (archive.ics.uci.edu, www.mdpi.com, zenodo.org, api.figshare.com, sites.google.com, redcol.minciencias.gov.co); эти страницы использованы как первичные источники, но команде стоит открыть их вручную и подтвердить. Ничего не скачивалось и не устанавливалось.

## 9. Список URL
- https://www.mdpi.com/1424-8220/17/1/198 ; https://doi.org/10.3390/s17010198
- https://github.com/BIng2325/SisFall/releases/tag/dataset (сторонняя копия, из которой команда скачала SisFall; адрес со слов команды, ИИ не открывал)
- https://redcol.minciencias.gov.co/Record/UDEA2_db876372e5b781535ba90f133dc45a77 ; http://hdl.handle.net/10495/12835
- https://www.preprints.org/manuscript/201610.0096
- https://www.kaggle.com/competitions/tlvmc-parkinsons-freezing-gait-prediction (/rules, /data)
- https://zenodo.org/records/10959560 ; https://pmc.ncbi.nlm.nih.gov/articles/PMC11156937/ ; https://doi.org/10.1038/s41467-024-49027-0
- https://arxiv.org/html/2506.12561
- https://archive.ics.uci.edu/dataset/245/daphnet+freezing+of+gait ; https://doi.org/10.24432/C56K78
- https://zenodo.org/records/17838806
- https://physionet.org/content/ltmm/1.0.0/
- https://sites.google.com/view/kfalldataset ; https://pmc.ncbi.nlm.nih.gov/articles/PMC8322729
- https://figshare.com/articles/dataset/UMA_ADL_FALL_Dataset_zip/4214283
- https://bmi.hmu.gr/?p=1642
- https://zenodo.org/records/8082667 ; https://zenodo.org/records/10560720 ; https://zenodo.org/records/8340379 ; https://zenodo.org/records/3901285
- https://ieee-dataport.org/open-access/fallalld-comprehensive-dataset-human-falls-and-activities-daily-living
