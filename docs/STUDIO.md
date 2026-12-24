# RattleStudio (Windows)

사람이 쓰는 창입니다. AI가 엔진을 쓰는 방법은 [AGENTS.md](../AGENTS.md)에 있습니다.

## 시작

`rattle-studio.exe`를 빈 폴더에 두고 더블클릭합니다. 설치할 것은 없습니다. 처음 켜면 옆에 `games`(예제 게임)와 `Custom` 폴더가 생깁니다.
서명이 없는 프로그램이라 Windows가 "PC를 보호했습니다"라고 막을 수 있습니다. 그때는 "추가 정보"를 누르고 "실행"을 누릅니다.

## 창

| 창 | 하는 일 |
|---|---|
| 게임 (디버그) | 게임을 실행합니다. 오류가 나면 멈추고 무엇이 잘못됐는지 보여 줍니다. 오른쪽 아래에 엔진 명령을 직접 적을 수도 있습니다 |
| 쉬핑으로 보기 | 도구 없이 전체 화면으로, 처음부터 실행합니다. 오류가 나도 멈추지 않습니다. Esc로 돌아옵니다 |
| 데이터 | 게임 파일에 적힌 값을 표로 보여 줍니다. 바꾸고 저장하면 게임이 다시 시작됩니다. 엔진이 받아들이지 않는 값은 저장되지 않고, "되돌리기"로 돌아갈 수 있습니다 |
| AI 대화 | 이 PC의 Claude Code에게 부탁합니다. AI가 게임을 고치는 동안 화면의 게임은 잠시 기다립니다 |
| 설정 | AI가 늘 따를 개인 지침, Custom 폴더의 위치, Claude Code의 위치 |
| exe로 내보내기 | 게임이 든 exe 파일 하나를 만듭니다. 받는 사람은 그 파일만 있으면 됩니다 |

키 배정은 게임이 쓰는 키 이름을 보고 정해지고, 오른쪽 위에 표시됩니다. 두 명이 하는 게임은 한 키보드에서 화살표가 1P, WASD가 2P입니다.

## AI 대화에 필요한 것

[Claude Code](https://code.claude.com/docs)를 설치하고 명령 창에서 `claude`를 한 번 실행해 로그인해 둡니다. 대화는 그 계정의 사용량을 씁니다.
AI가 쓸 수 있는 것은 엔진의 도구뿐입니다. 게임 폴더의 `.rw`와 `.md` 파일을 읽고 쓰며, 다른 파일이나 명령 창에는 손대지 못합니다.

## 직접 빌드

```sh
cargo build --release --manifest-path host/Cargo.toml                                    # Windows에서
cargo build --release --manifest-path host/Cargo.toml --target x86_64-pc-windows-gnu     # Linux에서, mingw-w64 필요
```
