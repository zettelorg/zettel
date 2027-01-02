# Changelog

## [0.3.4](https://github.com/zettelorg/zettel/compare/0.3.3...0.3.4) (2027-01-02)


### Features

* a database in the text of a page, media, formulas and folding, and importing from Notion ([#111](https://github.com/zettelorg/zettel/issues/111)) ([5a402c6](https://github.com/zettelorg/zettel/commit/5a402c67228637c00abea547bda4fac97621e19f))
* rows are dragged, public links show values, and an account can be deleted ([#110](https://github.com/zettelorg/zettel/issues/110)) ([277473b](https://github.com/zettelorg/zettel/commit/277473b6b943d65c0374b18b8be1c2c9f82c153f))

## [0.3.3](https://github.com/zettelorg/zettel/compare/0.3.2...0.3.3) (2027-01-02)


### Features

* search by meaning with a model of one's own, such as Ollama ([#108](https://github.com/zettelorg/zettel/issues/108)) ([c031c6d](https://github.com/zettelorg/zettel/commit/c031c6d677182bc5855e9634a98b6fdf878cb900))

## [0.3.2](https://github.com/zettelorg/zettel/compare/0.3.1...0.3.2) (2027-01-01)


### Features

* databases, an assistant, import of Markdown and Obsidian, and a better search ([#105](https://github.com/zettelorg/zettel/issues/105)) ([ec5d0f4](https://github.com/zettelorg/zettel/commit/ec5d0f406840a46946f18a6216b2c63b3bb46c31))
* search finds pages by what they mean ([#106](https://github.com/zettelorg/zettel/issues/106)) ([35e5941](https://github.com/zettelorg/zettel/commit/35e5941e748c322a2a94f37be9700cbd40adf8f9))

## [0.3.1](https://github.com/zettelorg/zettel/compare/0.3.0...0.3.1) (2026-12-31)


### Features

* import Zettel's own exports, comments on selected words with an inbox, and public links that can always be copied ([#102](https://github.com/zettelorg/zettel/issues/102)) ([8c97f90](https://github.com/zettelorg/zettel/commit/8c97f90d617caf3b4eda49463776243864c35cd2))
* **ui:** an open tab offers to reload after an update, and 0.3.0 is kept for upgrade tests ([#100](https://github.com/zettelorg/zettel/issues/100)) ([53bb6a5](https://github.com/zettelorg/zettel/commit/53bb6a540a4b9b7b0cfb01be3502cdbeeb73db1d))


### Bug Fixes

* the image and the Helm chart of a release are published again ([#103](https://github.com/zettelorg/zettel/issues/103)) ([c97278c](https://github.com/zettelorg/zettel/commit/c97278cca0dd1c3d9c82839cfe49f6ae6d568d26))

## [0.3.0](https://github.com/zettelorg/zettel/compare/0.2.2...0.3.0) (2026-12-31)


### ⚠ BREAKING CHANGES

* `PATCH …/pages/{page_id}` takes `title`, `icon`, `other_names` and `expected_titles` in the place of `edit`. A page that is recovered answers with its version alone.

### Features

* every task takes one call over MCP, and the API is easier to use ([#96](https://github.com/zettelorg/zettel/issues/96)) ([e94fdfc](https://github.com/zettelorg/zettel/commit/e94fdfc282da5059b7007bd3ad5180d47ed9c495))
* long lines of code can be wrapped, and a picture can be put to the left, in the middle or to the right ([#80](https://github.com/zettelorg/zettel/issues/80)) ([f76e61d](https://github.com/zettelorg/zettel/commit/f76e61d96da43ef29c54e6ec68132e168a822cf5))


### Bug Fixes

* **ui:** the sidebar reaches the bottom of the window on long screens ([#97](https://github.com/zettelorg/zettel/issues/97)) ([b7691a0](https://github.com/zettelorg/zettel/commit/b7691a02ba05f0b63686d58e9084f67e71a7035c))


### Continuous Integration

* a release of the server does not wait for a Mac, and main tries again without one ([#78](https://github.com/zettelorg/zettel/issues/78)) ([65eb369](https://github.com/zettelorg/zettel/commit/65eb369f5db1ebeccb67479c21ec5d4186d8d467))

## [0.2.2](https://github.com/zettelorg/zettel/compare/0.2.1...0.2.2) (2026-12-30)


### Features

* a thread of comments can stand on words of a page ([#61](https://github.com/zettelorg/zettel/issues/61)) ([1fb1678](https://github.com/zettelorg/zettel/commit/1fb1678563de588d7d58d028d7b26b303d8df4f0))
* changes at the sign-in provider count within minutes, rules in the browser, and the provider's own list (SCIM) ([#77](https://github.com/zettelorg/zettel/issues/77)) ([f9cd634](https://github.com/zettelorg/zettel/commit/f9cd634d8e0178b29cd579477580c139967107d5))
* the desktop app signs in through the system's browser, so that passkeys work ([#76](https://github.com/zettelorg/zettel/issues/76)) ([440136d](https://github.com/zettelorg/zettel/commit/440136d5b3ff95a92f91251a9c5f22cdb4d03042))
* the ground for properties and databases ([#40](https://github.com/zettelorg/zettel/issues/40)) ([905e68b](https://github.com/zettelorg/zettel/commit/905e68be74c640ddfff389a5e0c7ec73a56626c6))
* **ui:** comments on a page, with a panel, answers, resolve and reopen ([#62](https://github.com/zettelorg/zettel/issues/62)) ([928d136](https://github.com/zettelorg/zettel/commit/928d1368044c71efb769162bb3868f203434e0ce))


### Bug Fixes

* what somebody types stays in its paragraph when others or a program change the page ([#74](https://github.com/zettelorg/zettel/issues/74)) ([3a97b1f](https://github.com/zettelorg/zettel/commit/3a97b1f87520bdcf96916ec35f084d148e477ac0))


### Tests

* wait for a count, a door or the event itself in 38 more places ([#57](https://github.com/zettelorg/zettel/issues/57)) ([c7d64b9](https://github.com/zettelorg/zettel/commit/c7d64b99e09535cad66e4ddb75b71857b40de556))

## [0.2.1](https://github.com/zettelorg/zettel/compare/0.2.0...0.2.1) (2026-12-29)


### Features

* a release has the command line `ztl` for Linux and macOS among its files ([9ea4114](https://github.com/zettelorg/zettel/commit/9ea41146820653c2b5e5ff3935a4b80935f0fb04))
* make the MCP tools easier for AI clients: page text, uploads, smaller searches, and fewer arguments ([#71](https://github.com/zettelorg/zettel/issues/71)) ([e61142b](https://github.com/zettelorg/zettel/commit/e61142b9616f6ce764e1b8d83b77ddb50c2b7f2f))
* select several pages in the sidebar, to move them or put them in the trash together ([#70](https://github.com/zettelorg/zettel/issues/70)) ([d2641f0](https://github.com/zettelorg/zettel/commit/d2641f0ab0b2696388837d0b516ed9e944db633f))


### Bug Fixes

* the packages of the desktop app for macOS are built when no secret of Apple's is set ([#73](https://github.com/zettelorg/zettel/issues/73)) ([452e3c9](https://github.com/zettelorg/zettel/commit/452e3c93c81d440c4bcb12c2972a20ad4a9f585e))
* **ui:** a space typed at the end of a title stays while the title is saved ([#69](https://github.com/zettelorg/zettel/issues/69)) ([b1c9bfc](https://github.com/zettelorg/zettel/commit/b1c9bfcdb62abf9f3a5d176b456cc601397e6890))

## [0.2.0](https://github.com/zettelorg/zettel/compare/0.1.1...0.2.0) (2026-12-29)


### ⚠ BREAKING CHANGES

* several public links for one page, each with an address that can be copied again ([#47](https://github.com/zettelorg/zettel/issues/47))

### Features

* a desktop app for Linux, macOS and Windows ([#46](https://github.com/zettelorg/zettel/issues/46)) ([eefeb4d](https://github.com/zettelorg/zettel/commit/eefeb4d2f187da0e271ae0ce31141ef663cf3a3a))
* a link is shown as a card of its page, or as the player of its site ([#25](https://github.com/zettelorg/zettel/issues/25)) ([d86212a](https://github.com/zettelorg/zettel/commit/d86212aeaad635786213c7150b75d55d5c242a24))
* conversations with the assistant, kept for their person alone ([#23](https://github.com/zettelorg/zettel/issues/23)) ([0564b3c](https://github.com/zettelorg/zettel/commit/0564b3c98a32f1ed277b6aeedc0173362a5ba554))
* people are told of comments and have an inbox, and an export has the threads of its pages ([#24](https://github.com/zettelorg/zettel/issues/24)) ([b413d1e](https://github.com/zettelorg/zettel/commit/b413d1e899fa92c590af572617b1cde880ca0220))
* quick capture at /capture, a note saved to the private space ([#42](https://github.com/zettelorg/zettel/issues/42)) ([4022b1f](https://github.com/zettelorg/zettel/commit/4022b1f9be9324146b76b96c3fc576f6a5db9a3b))
* several public links for one page, each with an address that can be copied again ([#47](https://github.com/zettelorg/zettel/issues/47)) ([b2b833d](https://github.com/zettelorg/zettel/commit/b2b833d142e023844c41820473f0c96c8d6bcb8b))
* **ui:** show diagrams and HTML blocks on public links and in older versions ([#49](https://github.com/zettelorg/zettel/issues/49)) ([cafdd43](https://github.com/zettelorg/zettel/commit/cafdd4339b9f7c3c2bfcbade5089a9c779f8c522))


### Bug Fixes

* a clean-up of deleted files beside another, as after a restart, does not end in a deadlock ([#63](https://github.com/zettelorg/zettel/issues/63)) ([4fb87e6](https://github.com/zettelorg/zettel/commit/4fb87e67c67b5ba59018eef09bb9ce3d3dba98b7))
* a player that took the keyboard gives it back to the text, and a block that comes back has its button again ([#51](https://github.com/zettelorg/zettel/issues/51)) ([ecf5a89](https://github.com/zettelorg/zettel/commit/ecf5a899ef8d1d97cc761ed752d97cbb8f2339cb))
* a provider of language models is never where a cloud gives out credentials, by one list ([#64](https://github.com/zettelorg/zettel/issues/64)) ([a50182a](https://github.com/zettelorg/zettel/commit/a50182a647f2b985f71e9f5abcac1e598b4785af))
* a restore just after a stop is not told that Zettel runs ([#54](https://github.com/zettelorg/zettel/issues/54)) ([8586ff9](https://github.com/zettelorg/zettel/commit/8586ff9df28874ee955ce737331ae9ffbd910050))
* a text is put back only where one writing has all of its letters ([#27](https://github.com/zettelorg/zettel/issues/27)) ([bd9ce47](https://github.com/zettelorg/zettel/commit/bd9ce47aaab40258b2715d34bc40f44f1af20555))
* in the desktop app a press belongs to the page that was pressed, and no frame can spend it ([#56](https://github.com/zettelorg/zettel/issues/56)) ([25f4a69](https://github.com/zettelorg/zettel/commit/25f4a6966c05794afb610aac486839003849bae7))
* **server:** a socket that refuses a message ends its connection in order ([#65](https://github.com/zettelorg/zettel/issues/65)) ([4d700c4](https://github.com/zettelorg/zettel/commit/4d700c47b3ab7c4c45dbf0ba5ba498e36abfde0d))
* the bytes of deleted files all go, also when two clean-ups meet ([#48](https://github.com/zettelorg/zettel/issues/48)) ([fca783f](https://github.com/zettelorg/zettel/commit/fca783f6ae66763bed22b326961c30a8e9004dd8))
* the check before a change counts blocks that can only be read ([#41](https://github.com/zettelorg/zettel/issues/41)) ([0d4f9ca](https://github.com/zettelorg/zettel/commit/0d4f9ca247a92be4950f2a8318bc07f7df116815))
* where somebody asks for less motion, what changes is there at once ([#55](https://github.com/zettelorg/zettel/issues/55)) ([b46fb61](https://github.com/zettelorg/zettel/commit/b46fb615c43f73f477c4c4f55f7b84c316ab3f94))
* zettel migrate takes the lock of the server, and changes nothing beside one that runs ([#53](https://github.com/zettelorg/zettel/issues/53)) ([77dc1f3](https://github.com/zettelorg/zettel/commit/77dc1f3bcdb2bb8a4e871b2451aad8c53f6170b1))


### Performance Improvements

* **ui:** the first screen does not wait for the toasts ([#58](https://github.com/zettelorg/zettel/issues/58)) ([f279333](https://github.com/zettelorg/zettel/commit/f279333033fe58fc548f526f591de09875fcb550))


### Tests

* a journey loses the commit of the change that it makes, and of no other ([#52](https://github.com/zettelorg/zettel/issues/52)) ([56c9fcf](https://github.com/zettelorg/zettel/commit/56c9fcf4aec1938f5e7313ad4fccaf3368ee4ffb))
* four tests wait for what they mean, and a screen that crashed fails its test ([#59](https://github.com/zettelorg/zettel/issues/59)) ([486aa04](https://github.com/zettelorg/zettel/commit/486aa0401d34f1cf38820d0b8b8c89020c12231c))
* keep the migrations and the data of 0.1.1 for upgrades ([#43](https://github.com/zettelorg/zettel/issues/43)) ([2ca0c39](https://github.com/zettelorg/zettel/commit/2ca0c392b889f2f41f296d219a49e6064de3b2e6))
* the test of the toasts no longer times out in WebKit ([#60](https://github.com/zettelorg/zettel/issues/60)) ([bfeac7a](https://github.com/zettelorg/zettel/commit/bfeac7a93b74f013aef948faf6a45dc2050de2d6))
* wait at a door or on a held clock, not for a time ([#50](https://github.com/zettelorg/zettel/issues/50)) ([3466e5a](https://github.com/zettelorg/zettel/commit/3466e5ae4957716297d3e102d6382b5a1a24d08c))
* wait for the thing itself, not for an amount of time ([#45](https://github.com/zettelorg/zettel/issues/45)) ([2a4f9d6](https://github.com/zettelorg/zettel/commit/2a4f9d6e1ec32f695cc784dad10d710d395c7ac8))

## [0.1.1](https://github.com/zettelorg/zettel/compare/0.1.0...0.1.1) (2026-12-28)


### Bug Fixes

* a change that is stored is answered so when the database goes away at its commit ([5fca23a](https://github.com/zettelorg/zettel/commit/5fca23a209569cb471c4c45eb6a2dba97bed9844))

## 0.1.0 (2026-12-28)


### Documentation

* release-please writes no version.txt here ([0484f3f](https://github.com/zettelorg/zettel/commit/0484f3f5d5196a1c227c0211da01679757c35071))
* release-please writes version.txt as well ([b0060c5](https://github.com/zettelorg/zettel/commit/b0060c5741df8675d730ec80e9da29529a3b583d))


### Continuous Integration

* release-please keeps the pull request of the next release and tags it ([80fef84](https://github.com/zettelorg/zettel/commit/80fef840b6c9de49fa27613d37f91fa1da86f7a5))
* release-please keeps the pull request of the next release and tags it ([1731166](https://github.com/zettelorg/zettel/commit/17311663e960291524affbaa688556e60881b0d6))
* the changelog of the first release begins where releases were set up ([986672b](https://github.com/zettelorg/zettel/commit/986672b773a94470a4dacfbf3f43d8b96db0778a))
* the key of the release app is in an environment that only main may use ([0319c02](https://github.com/zettelorg/zettel/commit/0319c02317c82caca5d0fbb3570084059e936652))
