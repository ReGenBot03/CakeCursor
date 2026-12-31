# CakeCursor

순수 네이티브 Rust + Win32 절차적 3D 타원체 메타볼 2족 보행 데스크톱 트레이 펫 (`개떡이` & `독냥이`, 최대 3마리 동시 출력) + 실시간 애니메이션 에디터(`CakeEditor`).

외부 런타임·DLL·WebView 없이 Windows OS 기본 DLL만 사용하는 단일 실행 파일로 동작합니다.

## 캐릭터 (최대 3마리 동시 출력)

- **독냥이 (`Doknyang`, 선두)**: 짙은 차콜 블랙 고양이, 한쪽 끝이 접힌 비대칭 넓은 귀, 빨간 목줄(`#C62626`) + 작은 3D 금색 방울, `:3` 입, S자 긴 꼬리
- **개떡이 (파란줄) (`Gaetteok Blue`)**: 밝은 아이보리 크림 모찌 톤(`#FDF7F4`), 처진 강아지 귀, 파란색 목줄(`#4D96E6`) + 작은 3D 은색 방울, 일자(`—`) 입, 짧은 꼬리
- **개떡이 (회색줄) (`Gaetteok Gray`)**: 밝은 아이보리 크림 모찌 톤(`#FDF7F4`), 처진 강아지 귀, 옅은 회색 목줄(`#B4B8C0`), 일자(`—`) 입, 짧은 꼬리
- **아웃라인 옵션**: `White` / `Black` (`#191919`) / `Theme` (Windows 창 배경색 자동 연동) / `None`
- **액세서리**: 꺾인 3D 산타 모자(`Santa`), 3D 입체 새싹(`Sprout`), 머리 위 오른쪽 편심 빨간 눈알 장식(`Eyeball`), 그리고 5-캡슐 3D 입체 천사 날개(`Wings`, 장착한 캐릭터만 고속 이동 시 `Fly`)를 지원합니다.

## 주요 모션 & 기능

1. **이동 & 다중 대열**:
   - 날개 OFF: 2족 걷기(`Walk`) 및 고속 달리기(`Run`, 뒤편에 반투명 먼지 구름 이펙트)
   - 날개 ON: 고속 이동 시 날개를 퍼덕이며 날아다니기(`Fly`, 먼지 구름 없음)
   - 다중 캐릭터 시 선두의 최근 `1.0s` 최고 속도 기준 후열 A `98%` / 후열 B `96%` 3단계 속도 체인으로 부드럽게 추적하며, 정지 시 정삼각형 대형으로 걸어서 정착합니다. (멀티모니터 경계 넘나들기 및 바디 중심 화면 경계 클램프 지원)
   - 마우스 휠 스크롤(상하 정면 `0°` / 좌우 우측 `+90°` 제자리 회전 후 구르기) 및 가운데 버튼 드래그(방향성 앞구르기): `Roll`
2. **클릭 / 드래그 / 공 굴리기**:
   - 좌/우/가운데 클릭 즉시 펀치(`PunchLeft`/`PunchRight`/`PunchBoth`, 선두 전용, 정지 클릭 시 후열 Idle 유지)
   - 커서 드래그(`>= 220ms` & `> 16px` 이동): `DragPush` (선두 전용)
   - 장난감 공 드래그: 양손으로 공 중심을 밀며 이동(`ToyPush`, 3D Z-버퍼 가림 처리)
3. **Shake Gently** (부드럽게 흔들기):
   - 선두 3종 랜덤(`GentleSpin` / `ButtWiggle` / `BellyFlutter`), 다중 모드 후열은 `ButtWiggle` 고정 동기화
4. **Shake Hardly** (세게 흔들기):
   - 뱅글뱅글 어지러운 눈으로 2바퀴 회전 후 쓰러졌다가 일어나 양손을 머리에 올리고 도리도리(`SpinFall`)
5. **Idle 6종 & 기지개/머리긁기/수면**:
   - ① 앉아서 갸웃거리기(`IdleSitTilt`) · ② 앉아서 두 번 끄덕이기(`IdleSitNod`) · ③ 무릎 껴안고 까딱거리기(`IdleHugKnees`)
   - ④ 옆으로 누워 쉬기(`LieSide`) · ⑤ 위를 보고 팔다리 파닥거리기(`SnowAngel`) · ⑥ 배 깔고 엎드려 다리 흔들기(`IdleProneKick`)
   - `16~30s` 간격 전환 시 각 `8%` 확률로 기지개+하품(`IdleStretch`) 또는 머리 긁기(`IdleScratch`) 1회 실행
   - 5분(`300s`) 연속 정지 후 수면 시간대 가중 `40~70%` 확률로 옆으로 누워 잠들기(`Sleep`) 진입
6. **저작권 프리 자체 합성 효과음 12종**:
   - 절차적 DSP로 합성한 12종 효과음을 4-bit IMA-ADPCM으로 내장해 지연 디코딩하며, 무음 `1.5s` 후 오디오 스레드가 완전 휴면(`Condvar`)합니다.
7. **리디자인 설정 팝업 & 편의 기능**:
   - 트레이 아이콘 좌클릭으로 4탭 설정 팝업(`Characters` / `Toys` / `Settings` / `Credit`) 열기, 우클릭으로 `Settings` / `Exit Program` 메뉴 열기
   - **반투명화**: 타이핑 중 반투명(`GetLastInputInfo`, 키보드 훅 없음) 및 커서 겹침 시 반투명(`Shake` / 휠 / 가운데 버튼 드래그 예외)
   - **일시정지 단축키**: 기본 `Ctrl + Alt + P` (설정 팝업에서 클릭 후 키 입력으로 변경 가능)
   - **기본 설정**: 3마리 활성(독냥이 `Eyeball`+`Wings` `White` `120%` · 개떡이 파란줄 `Santa` `Theme` `100%` · 개떡이 회색줄 `Sprout` `Theme` `80%`), 볼륨 `25%`, 털실공·축구공 활성
   - 실시간 애니메이션 스튜디오(`CakeEditor.exe`, `%LOCALAPPDATA%\CakeCursor\custom_anim.json` 핫리로드)

## 빌드 방법 (Windows MSVC 권장)

### GitHub Actions 자동 빌드 (권장)
- `main` 브랜치에 푸시하거나 GitHub `Actions` 탭에서 **Build Windows MSVC Release → Run workflow**를 실행하면, `windows-latest` 환경에서 `dev-audit` 스모크 테스트 후 경량 MSVC 릴리즈 아티팩트(`CakeCursor-Windows-x64-MSVC.zip`)를 자동 생성합니다.
- `v*` 태그 푸시 시 GitHub Releases에 `CakeCursor_Windows_x64.zip`과 `SHA256SUMS.txt`가 자동 첨부됩니다.

### 로컬 직접 빌드
```powershell
# 경량 배포 빌드 (strip + fat LTO)
cargo build --release --locked --target x86_64-pc-windows-msvc --bins

# 스모크 테스트 및 검수 시트 빌드
cargo build --release --locked --features dev-audit --target x86_64-pc-windows-msvc --bin CakeCursor
```

## Credits

- Based on Original Project by Bitan Paul (`@bitan_builds` — https://x.com/bitan_builds/)
- Copied & Edited with Gemini Neon on Anti Gravity
- Enhanced & Polished by MiroseV & ReGenBot 03
- MiroseV (https://github.com/MiroseVenner)
- RGB03 (https://regenbot.tistory.com/)
