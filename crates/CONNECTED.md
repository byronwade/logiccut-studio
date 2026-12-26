# Connected tools

Copies of the tool crates that Studio runs, with the SHA-256 of every file as it was copied on 2026-12-22 from the `media-tools` worktree. `media-transcript` and `media-captions` were copied on 2026-12-23, `media-textedit` on 2026-12-25.
To refresh one, copy its whole folder again without `target`, run its tests and the checks in [CONNECTING.md](CONNECTING.md), then replace its table.
Do not edit a copy here. Change the source and copy it again.

| Studio tool | Program and preset | Tracker entry |
|---|---|---|
| Find cuts (`shots`) | `media-tools shots` | AI-10 |
| Check this file (`check`) | `media-tools qc` | AI-52 |
| Make versions (`versions`) | `media-deliver deliver` | AI-51 |
| Make captions, the words (`words`) | `media-transcript transcribe` | AI-07, AI-13 |
| Make captions, the lines | `media-captions captions-fit` | AI-30 |
| Cut the movie by its words | `media-textedit edit` | AI-18 |
| Tighten pauses (`pauses`) | `media-textedit silence` | AI-19 |

## media-core

| File | SHA-256 |
|---|---|
| `.gitignore` | `306fd52e74fca6746e12acc750f232de15e71da917756a1270d74c91f5eb7368` |
| `Cargo.lock` | `1a6076a96f8bc0854100a65b5fedb9d10c3da15133d70a5e676d4a93bae243a7` |
| `Cargo.toml` | `171c458ef776ac1a741830b3364a70ab8f36f022bf8922fdbbf9e32c6f1e4547` |
| `src/ff.rs` | `0676e109abdf0d1ab8d4f4011748fa8afb361ef2397dd7a79b20aaf6e5ed52a3` |
| `src/lib.rs` | `f2840e8684dda80afe7f2dd2c281255b0ad5e788cc67d754f084d820bd26205c` |
| `src/originals.rs` | `72b05129fe2f6f6a49734bd6b4fb4a696e346a4af68de19b83f3934c0cd74a47` |
| `tests/run.rs` | `1626c52112f9c8fee1fc64bc6fa12822597758887a6ddf8974fe19452cd0e7b1` |

## media-tools

| File | SHA-256 |
|---|---|
| `.gitignore` | `306fd52e74fca6746e12acc750f232de15e71da917756a1270d74c91f5eb7368` |
| `Cargo.lock` | `da2be1e297000c953dda1efa3a2d714b60b2a41c08650c7f0290b4bdf7a3a6ed` |
| `Cargo.toml` | `334f6c2b6feed30ecb6ce7d3777ec0ef4c66d5db22938f67fa720c55d92a7753` |
| `src/files.rs` | `06d937d57f21eec60fb2c437b1c112ab7cc49543c2202159c872608a05b15072` |
| `src/ingest.rs` | `9cb8b52ff3f241921dc3009c2f4bc66d104befdfedf41b400ff2b521a9ecd7b2` |
| `src/lib.rs` | `11fe6288c3c5156faee7aae56e5ee4ac6428be8b082fe8c887fdf6f485779cca` |
| `src/loudness.rs` | `347f9804c289d16b3189e4fc9b3e73c9de11dee7fc3a6e5ba9ae7b7e39c8d3e0` |
| `src/main.rs` | `e6310d120bc42f13760f2600a378d00693fb3b7d7d5ce3f9e53573f6c18e60b2` |
| `src/qc.rs` | `e8521e08e1c50a118c6879f3e28e249fa08b0eda8957467ff426aace9e706808` |
| `src/shots.rs` | `a34ae84de35d7ead7f120d6cfd3cc51cda5a89d82cea46449dbc19b62bd7394a` |
| `tests/common/mod.rs` | `bc7a014f09611098ab66d3018ad2552844d95fc496fde82fdfe9528782ac2299` |
| `tests/ingest.rs` | `2b98732e137cb48919b6d028a38b37d3ad0da699492841c27ded2394756d2604` |
| `tests/loudness.rs` | `c00c4bd6256b380883a4a731f2b6eb6783b7b0b6571ff245f740e643300c49f7` |
| `tests/qc.rs` | `00e58cf545ee76716e230fe4655f41086d4006237408067d7158f71c16bc9dea` |
| `tests/shots.rs` | `7e5e87aa9180b4b11e5946832244ec7e8f28837aa8e2f3d8e1803cd8b869d18a` |

## media-deliver

| File | SHA-256 |
|---|---|
| `.gitignore` | `306fd52e74fca6746e12acc750f232de15e71da917756a1270d74c91f5eb7368` |
| `Cargo.lock` | `8c8f2fd34b2aa8eb8cd45bb6e9c18cd3aae81e501593a7599e776488c1d87de7` |
| `Cargo.toml` | `3b9dad2929439f413d9cbcfe9956a289a533bda8f6f02e34e0a17af6b8c73b1e` |
| `src/archive.rs` | `00eeacc69ef065791fd4673fbc0729746a861ff644bf88cf72b058116f1e6d35` |
| `src/audio.rs` | `3aa04c7f3362f2f3836135d701b871165c5f5f7bd8c9efcffae1d17d9eca4235` |
| `src/children.rs` | `ee49ecb221559cb2796380c310da82ef1c6bf65a0b8130abf903fbf38c3fe1f0` |
| `src/cleanup.rs` | `8d3bd17b867b7c69e12f727939719c2858b378cdd7c3002c45a57508b640a802` |
| `src/deliver.rs` | `100975a718dcc00f8214bf3532c90442c96de41ef2f347a4c9e367aefd9e57b3` |
| `src/disk.rs` | `c41af32ab0e535dc697ac28d157df42cd2b83c426cd76938d43ad823cfc641db` |
| `src/encoder.rs` | `9fbb0338c57ffe6271b4f498a4534e04c8852736b646beb484fc95f92bf64a4e` |
| `src/lib.rs` | `8fcedde17db930551c408fb91c72304c15efe232e684d95540898dd57a22ba4a` |
| `src/main.rs` | `1be5ebce0d5bcd3971d1b7b0a97c2ab76f670486def2f5f3989347948cd35c7a` |
| `src/names.rs` | `0d42f2c016badf877ed14c96d31e0ff171576358ebbba0db96b359746785b88a` |
| `src/presets.rs` | `247851b648aa8bfa59764c74b414e5885ac184fa01d74ae0db5ee453a4849525` |
| `src/probe.rs` | `e1e8cabce3b9e84517b13a70ea07ac1f7a965c0a96fff0a0d1dc5e6c9400d041` |
| `src/project.rs` | `06395eb0c1fedebc1862fd9350a37a7d5e3d5c5d68122a8cbbfecc2e19e42cd1` |
| `src/render.rs` | `9375621dc115ccc6a14e73ed6ec50184e82e2f0598991f775565a7b34e5a55ff` |
| `src/trim.rs` | `531f00ad5af35f541b93e488fad14a5914597007fd65e0d1723e0f99e103548c` |
| `tests/archive.rs` | `160606d8999db4bba5091f4ee325720c203f93e7a28bb6934d6ead1cedb21335` |
| `tests/cleanup.rs` | `ac39b776468ccb4e51ac5eee5368a1f1019be5323a72bcedeadea321cabc624a` |
| `tests/common/flaky_ffmpeg.rs` | `241aae7cc32cfd6ddc167a3e138f755c34c3071ca15314b4c86794c545c513f5` |
| `tests/common/mod.rs` | `aec814b038142424dde998f2b75c55f0319f07518068788a6e7c67d6a15cdb8a` |
| `tests/deliver.rs` | `ef1c5e35e722ce37b8e95e9513ff6461874167c93e45a03894d92086e209ccc9` |

## media-transcript

| File | SHA-256 |
|---|---|
| `.gitignore` | `306fd52e74fca6746e12acc750f232de15e71da917756a1270d74c91f5eb7368` |
| `Cargo.lock` | `7950119e23e461fb9ea78cfa330ffff323493ab9df5d47753cb2d4eade0c57e9` |
| `Cargo.toml` | `ab60a09ced0e8d07eae9eeec4ff1a52a2459af23318b48c863922b4874a14834` |
| `examples/beep_engine.rs` | `c351beb00e8508fa61bcfd3c4eb57c0a22d6a9189d46151f1e143988b351d060` |
| `src/audio.rs` | `1a676efb54ba40caedc771961db6ae9af57daa9f60497c9ba56e1880a5d674d8` |
| `src/children.rs` | `71e72f966b86cfacb6810edc0bd99c2302f77060e774f4beddea007b274eafac` |
| `src/clock.rs` | `b03fc6d16f97a9c12a89f435728b89dbdcf2ce565da533fa358a896664c44776` |
| `src/engine.rs` | `2df95da995e9de9ec1185b1982cc43e941eed5c9b4af94a6598a6148d0022c9f` |
| `src/helper.py` | `6a05e3a7a3fb7fa082e359ec5fe1fb86bd50d7ad0abe01d2f1084ea73faf2947` |
| `src/lib.rs` | `d4b901ca3813d6387c8d77fc618bd875de209026d0463bfa00e07f991f365506` |
| `src/main.rs` | `88201f3d65255e8b3e001d5680841c172d7ccf3c149033a7ab46aacffaffbd6b` |
| `src/numbers.rs` | `7dfe5bea4f146b41f7ac72114c672c684e9880cf537ee68e2868b54b2af207cd` |
| `src/search.rs` | `975b90e8374766dcdbbf2060ad156b57a974221b64da2f186e26c8694d557cf3` |
| `src/timing.rs` | `ce68fc8c18fc65886cc41199a92a290de429e69cf8c3a56cc72181e26ea119c6` |
| `src/transcribe.rs` | `4a0deb506a4b7c51113a8b3ef0bc88cdc0a9c7dd3471463e47b89ee7745e22ec` |
| `tests/common/mod.rs` | `3a24c04a3d4433faade2ce840608a447e2eac0f76680783285499860d1c9c0bc` |
| `tests/repair.rs` | `5b8c5b964d03904fe3abc814136d6c959e1228a8b125f7b09b25f1ffc5b89959` |
| `tests/resume.rs` | `cdbd4d19d0d0c3296274b8671b8e348c979cf4f45842708492ee6a1bafcec5f1` |
| `tests/review.rs` | `60587dfe60621c6e746670d3f4db5b29aea73f01934a822c68e20a4f34c1d6be` |
| `tests/script-main.txt` | `e4cedb24061797aa140a7c4968e2421951b79f6404193b9efef8befe8123c7a6` |
| `tests/script-other.txt` | `c06b7fd264e767e82ac32234c95638b0a96052970dc66c09750ea6fa7d2a6f2b` |
| `tests/search.rs` | `b45fb71ace1d997200a1c6e7eefe38d5cb0aacfbaf181091b6381af773c80b03` |
| `tests/speak.ps1` | `bff73acea5029757711dc6992d40df73c3f3cb4ab78d080a51b9743d78235cd3` |
| `tests/speech.rs` | `313f110aaa18fad7ab1bd9077545993710e9db4ebe75ee2b3a98fd91bbd3ae18` |
| `tests/timeline.rs` | `31b289066266a800be980052daca5a447b11b04124d0b9b32362e987b485e31d` |

## media-captions

| File | SHA-256 |
|---|---|
| `.gitignore` | `306fd52e74fca6746e12acc750f232de15e71da917756a1270d74c91f5eb7368` |
| `Cargo.lock` | `e0b513ee7152b794dbdee6268e48efb9a5a46d8235519628783256a3029f5690` |
| `Cargo.toml` | `9bae33ed8846fe7457baf24939af61d9cfc06218628e8579a0ce1fe9fe35b445` |
| `src/ass.rs` | `08f6e2d121fc46de7b62d30cbeb1471b52c366ac86216f0baf5fe8c706e99cb9` |
| `src/attach.rs` | `89094de128087699b89c82bcd7331d608ffb93340fe02154fa3c9880124d35d2` |
| `src/burn.rs` | `422b21abd0c1ff288cfa3b51fdad88c76c690c73030607fa3100f1136b944591` |
| `src/fit.rs` | `533833676a46670c63ec0cf95c547fae858ecbf186dc5d9edd96428d898513d7` |
| `src/lib.rs` | `41d6166d40f0768bb5a4b1c2677459e3a4cbb99410d0c080eece6ee63b25fffb` |
| `src/main.rs` | `5e63db20a08436f5f417ba1e6de002e1f3bf749ee89df11cd9e4f1dccfaeb4a4` |
| `src/markup.rs` | `25432b76b466a16c235534f0b234b824804787858edb49b8dc3de477df304351` |
| `src/model.rs` | `a4c38b6220adb68a3245885ea3112f5ab491af5b7e6e063d188c043bb7910231` |
| `src/read.rs` | `8d6d7fa4b14d44a772f115f418a89d5398f919193969039bbf7721a8530c32d6` |
| `src/video.rs` | `d759cc40390ae60b6b10660fe5cab7af06ac1c291c1ddd40d52f9566d515e099` |
| `src/write.rs` | `fbec80fdf93204c837bd190e78d6dfdf4b86733c6029e486a61af51995b932d6` |
| `tests/burn.rs` | `2371a352993885a79aa0d3b33eee0209d665a052e7c56ae4a7a68f9ba248c132` |
| `tests/fit.rs` | `67773b714f49770e9cde1fc9dbb10e3700fa51131bd1ae8de9e8253a822810e9` |
| `tests/fixes.rs` | `ff538b5d9422f0610b06fb560d157ea3dcc33a8e243686a054d50b381bc5b739` |
| `tests/formats.rs` | `ee9f583e3c8b05e7c118c972ec816e7985199d5c8ae35021daff5a5d71f2dcab` |
| `tests/review.rs` | `59d5defbb4522712bd0b5edfc8bf1599c3fc795abba679448461e9914266dee9` |
| `tests/speed.rs` | `cbb9bd7f12af6a623f53748e52b3a849512ab37a90543041ccf02624dfb2cdc1` |

## media-textedit

| File | SHA-256 |
|---|---|
| `.gitignore` | `306fd52e74fca6746e12acc750f232de15e71da917756a1270d74c91f5eb7368` |
| `Cargo.lock` | `692b19af02d2e6ea44a18e8cd3997e97e00713f7495abde7463f1865d4121b52` |
| `Cargo.toml` | `bcafc391ad614842f23ff20dccb06ff249b9d378de8ecd6afc3887c7c5f57bff` |
| `src/background.rs` | `ab5fdd2185652747a8ba23cc269d3a32d2f89919cc13a8b0a1d304b8e2b01d6e` |
| `src/edit.rs` | `423b4a6ba1091388692badf5fc7e52af8c5422dc790095d6c15fc26fdb05cecf` |
| `src/fillers.rs` | `b763ab591b3147452a06adf767adbde66858f4c4c2e624325b70893158dc994e` |
| `src/levels.rs` | `ae24bf84204d50d821d12f7bdbddda23b516a713782510a2c1e2246fd82d5c22` |
| `src/lib.rs` | `627b08024a7007bb66c76c8379cdb75ccf6e6356c074fd2c0a9333370c31417b` |
| `src/main.rs` | `b58912ac7d39879068a78bd80968c960274826d0d0179fbc5e984f3cc6204a5f` |
| `src/media.rs` | `30ef562b782d25d7e9107ec0654ed143d49a8091f8744a7184476dfc8d0f46d7` |
| `src/preview.rs` | `d0ae67f4a17e1d5523daaf8629b646950fb506202ed537df21b0828e7211a4f2` |
| `src/silence.rs` | `7b45d81f69ac2e64d0ae6961f3a5af155952ba5b3e22af8b8939af4d85885064` |
| `src/timeline.rs` | `00a36785dc7721729abdd4656a9e7cb9ba82d8180fd2316d20a9667634d252d2` |
| `src/tone.rs` | `9353f2739ad0e2112c1793c90616e517c722cc9ec9cf9b9c65bff6d949b0c3d3` |
| `tests/common/mod.rs` | `83dd074911932f007ac5b08304f631977a3d151335217476bde922f502493699` |
| `tests/edit.rs` | `45049faa40bd7bd45cdcd4b0099157486c6324a612575e49ceb4949a205cdd96` |
| `tests/fillers.rs` | `544f3b29187ad95135f2e1b783ad0188b7d9fac1fac6c6cffe6a068b39bce27a` |
| `tests/preview.rs` | `cd240d2a7ef66729a3cda4cc30e2f819c2329385554311a4764d32db334bae3b` |
| `tests/silence.rs` | `1f075ae945276b739972fb98c099983ff528a0bb1c38539aef4ee173f7898241` |
| `tests/speed.py` | `bdc393dfbf89ce7e7fb2d57a4aea1944cc5149f40b07a52895e0b75cd300a8c7` |
