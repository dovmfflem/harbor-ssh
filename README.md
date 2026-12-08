# Harbor SSH · Rust

**Windows x64용 네이티브 SSH 터미널과 SFTP 클라이언트**

Rust로 만든 포터블 EXE 하나에 SSH, SFTP 파일 관리, 로컬 CMD·PowerShell, 세션 보관함이 들어 있습니다. Windows 10 버전 1809 이상 또는 Windows 11 x64에서 설치 과정 없이 실행할 수 있습니다.

[Rust 소스 브랜치](https://github.com/dovmfflem/harbor-ssh/tree/rust_v1) · [원본 Harbor SSH](https://github.com/YunTaeIl/harbor-ssh) · [MIT 라이선스](LICENSE)

## 빠른 시작

1. `Harbor-SSH-Rust-x64.exe` 또는 파일명에 버전이 붙은 Rust EXE를 실행합니다. 소스에서 만들려면 [Windows x64 빌드](#windows-x64-빌드)를 참고하세요.
2. 왼쪽 **세션 → + → 새 세션**에서 서버 주소, 포트, 사용자 이름과 인증 방식을 입력한 뒤 **저장 후 연결**을 누릅니다.
3. 첫 연결 때 표시되는 서버 키 지문을 서버 관리자에게 받은 값과 비교하고 승인합니다. 연결 후 왼쪽 **SFTP**에서 원격 파일을 열 수 있습니다.

같은 호스트와 포트의 세션은 저장된 서버 키 지문을 공유합니다. 지문이 바뀌면 연결이 중단됩니다. 서버 키 교체를 관리자에게 확인했다면 **세션 편집 → 저장된 서버 키**에서 이전 지문을 지운 뒤 새 지문을 검증하세요.

## 주요 기능

| 기능 | 화면에서 할 수 있는 일 |
| --- | --- |
| **SSH 터미널** | 탭을 나누거나 별도 창으로 옮기고, 다시 연결할 수 있습니다. 로컬 CMD·PowerShell과 터미널 다크·라이트 색상도 선택할 수 있습니다. |
| **SFTP** | Windows 탐색기와 파일·폴더를 양방향으로 끌어 놓습니다. 목록 정렬, 다중 선택, 이름 변경, 삭제, 권한 편집을 지원합니다. |
| **세션 가져오기** | MobaXterm, WindTerm, 이 PC에서 연결된 Tailscale 장치의 세션을 가져옵니다. |
| **작업공간 프리셋** | 탭 순서, 분할 배치, 분리한 창과 SFTP 경로를 이름과 설명을 붙여 저장합니다. Windows 바로가기에서도 열 수 있습니다. |
| **동시 명령** | 현재 창에 열린 SSH 탭을 격자로 보고, 대상 탭에 키보드 입력을 함께 보냅니다. |
| **서버 상태와 SSH 터널** | 연결된 서버의 CPU·메모리·디스크·네트워크를 조회하고, 세션별 로컬 포트 포워딩을 설정할 수 있습니다. |

## 세션과 작업공간

- 왼쪽 **세션 → + → 세션 내보내기**에서 저장한 세션과 폴더를 JSON으로 백업합니다. **세션 가져오기**에서 이 파일을 선택해 복원할 수 있습니다. 백업에는 비밀번호, 개인 키 파일의 내용, 서버 키 지문, 프리셋이 포함되지 않습니다.
- **세션 가져오기**에서 MobaXterm `.mxtsessions`, `.moba`, `MobaXterm.ini` 또는 WindTerm의 `terminal/user.sessions`을 엽니다. 미리보기에서 가져올 세션과 저장할 폴더를 고릅니다. MobaXterm의 한글 Windows CP949 내보내기도 지원합니다.
- 가져온 세션의 비밀번호는 첫 연결 때 입력합니다. 상대 경로나 MobaXterm 변수로 지정했던 개인 키는 **세션 편집 → 개인 키 파일**에서 다시 선택합니다.
- **Tailscale 로고**를 누르면 이 PC에서 이미 연결된 Tailscale의 장치 IPv4를 불러옵니다. 세션은 **Tailscale** 폴더에 `IPv4(hostname)`, SSH 포트 22로 저장됩니다. 폴더 우클릭의 **새로고침**으로 새 주소를 추가할 수 있습니다.
- **Shift**로 범위를, **Ctrl**로 항목을 하나씩 선택합니다. 우클릭으로 선택한 세션을 함께 연결·삭제·Ping하거나 폴더로 묶습니다. 세션을 폴더에 끌어 놓아 이동할 수도 있습니다.
- 상단 **Ping**은 저장된 호스트를 한 번 확인합니다. 응답한 호스트의 세션 아이콘 오른쪽 아래에 작은 원이 표시됩니다.
- **Ctrl+P**로 열린 탭이나 저장된 세션을 찾습니다. 왼쪽 **최근**에서 마지막으로 사용한 세션과 프리셋을 각각 최대 5개 다시 열 수 있습니다.
- 상단 **설정** 또는 **Ctrl+,**에서 작업공간, 터미널 표시·입력, 새 SSH 세션 기본값, SFTP 다운로드 동작을 조정합니다.
- **설정 → 터미널 → GPU 가속 렌더링**에서 Direct2D 하드웨어 가속을 켤 수 있습니다. 가속이 불가능한 경우 GDI로 전환하며, 현재 렌더러를 같은 탭에서 확인할 수 있습니다.
- **프리셋 → 현재 작업공간 저장**으로 작업 배치를 기록합니다. 프리셋을 열면 새 SSH 연결과 저장된 화면 배치가 복원됩니다. SSH에서 실행하던 프로세스와 이전 터미널 출력은 복원 대상에서 제외됩니다.
- 로컬 포트 포워딩은 **세션 편집 → SSH 터널 → 설정**에서 등록합니다. 연결 중 이 PC의 `127.0.0.1` 포트가 SSH 서버에서 접근할 수 있는 대상 호스트와 포트로 이어집니다.

### 여러 SSH 탭에 파일 배포 (v1.12.16부터)

1. **동시 명령**을 켜고 배포하지 않을 탭에 **제외**를 체크합니다.
2. **파일 배포**에서 로컬 파일을 선택하고 탭별 원격 경로를 확인합니다. 대상 경로는 각 SSH 터미널의 현재 작업 폴더입니다.
3. **배포**를 누릅니다. 한 번에 최대 8개 탭에 전송하며, 남은 탭은 순서대로 시작합니다. **배포 상태**에서 탭별 진행률과 결과를 확인할 수 있습니다.

현재 폴더를 확인할 수 없는 탭은 건너뛰고, 같은 이름의 원격 파일은 보존합니다.

## SFTP 사용 팁

- 탐색기에서 **원격 파일** 목록에 놓으면 업로드합니다. 반대로 원격 항목을 탐색기 폴더에 놓으면 해당 폴더에 다운로드합니다. 가상 파일 드래그의 상대 경로가 259자를 넘으면 **다운로드** 메뉴를 사용하세요.
- 우클릭 **다운로드**에서 Windows 저장 폴더를 고릅니다. 이름이 겹치는 파일은 **덮어쓰기**, **이름 변경**, **자동 번호 붙이기** 중에서 선택할 수 있습니다.
- **터미널 경로 따라가기**를 켜면 셸이 보고한 현재 경로를 따라갑니다. OSC 7·1337을 우선 사용하며, 지원되는 Linux OpenSSH 셸에서는 같은 SSH 연결로 현재 경로를 확인합니다.
- 폴더 전송에는 빈 디렉터리도 포함됩니다. 업로드와 다운로드는 원본 크기가 전송 중 증가하면 중단됩니다. 일반 폴더 전송은 최대 64단계와 100만 항목, 탐색기로 끌어 내려받기는 최대 10만 항목을 지원합니다.

<details>
<summary>Bash에서 현재 경로 보고 켜기</summary>

아래 한 줄은 현재 셸의 프롬프트에 적용됩니다.

```bash
__harbor_cwd() { printf '\033]1337;CurrentDir=%s\007' "$PWD"; }; [[ $PS1 == *'$(__harbor_cwd)'* ]] || PS1+='\[$(__harbor_cwd)\]'; __harbor_cwd
```

</details>

## 기존 Harbor SSH에서 전환

Rust 버전과 기존 Electron 버전은 같은 Windows 계정의 `%APPDATA%\Harbor SSH`를 사용합니다. 기존 세션, 저장된 서버 키 지문, 즐겨찾기와 프리셋을 이어서 사용할 수 있습니다. 저장된 암호와 개인 키 암호를 열려면 원래 Windows 계정과 같은 폴더의 `Local State`가 필요합니다. 개인 키 파일은 기존 위치에서 읽습니다.

구버전으로 돌아갈 때는 전송을 마친 뒤 Rust 앱의 모든 창을 닫고 같은 Windows 계정에서 Electron EXE를 실행하세요.

## Windows x64 빌드

빌드에 Rust stable의 `x86_64-pc-windows-msvc` 도구 체인과 Visual Studio Build Tools의 **C++를 사용한 데스크톱 개발**, Windows SDK가 필요합니다. 저장소 루트의 PowerShell에서 실행합니다.

```powershell
.\scripts\build-portable.ps1
```

결과 파일은 `dist/rust/Harbor-SSH-Rust-x64.exe`에 생성됩니다. 파일명에 버전을 붙이려면 `.\scripts\build-portable.ps1 -Versioned`로 빌드하세요.

| 소스 | 역할 |
| --- | --- |
| [native/desktop](native/desktop) | Windows UI, 로컬 터미널, SSH·SFTP 작업공간 |
| [native/ssh-transport](native/ssh-transport) | SSH 연결, 서버 키 검증, 포트 포워딩과 SFTP |
| [native/profile-store](native/profile-store) | 세션·프리셋 저장소와 Windows 인증 정보 호환 |
| [native/session-import](native/session-import) | MobaXterm·WindTerm 세션 가져오기 |

<details>
<summary>기존 Electron 소스 실행·빌드</summary>

Windows x64, Node.js 22.12 이상, Visual Studio Build Tools와 Windows SDK, Rust `x86_64-pc-windows-msvc` 도구 체인이 필요합니다.

```powershell
npm.cmd ci --omit=optional
npm.cmd run build:shell
npm.cmd run build:import
npm.cmd start
```

배포 파일은 `npm.cmd run build`로 만듭니다. 세션 가져오기 테스트는 빌드한 뒤 `npm.cmd run test:import`로 실행합니다. `HARBOR_IMPORT_BACKEND=js`를 설정하면 기존 JavaScript 가져오기를 사용할 수 있습니다.

</details>

## 라이선스

Copyright (c) 2026 YunTaeIl

프로젝트 코드와 문서는 [MIT 라이선스](LICENSE)를 따릅니다. 동봉한 Pretendard 글꼴은 Kil Hyung-jin의 [SIL Open Font License 1.1](app/fonts/OFL.txt)을 따릅니다.

