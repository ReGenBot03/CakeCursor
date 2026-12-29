# CakeCursor

순수 네이티브 Rust + Win32 절차적 3D 타원체 메타볼 2족 보행 데스크톱 트레이 펫 (`개떡이` & `독냥이`) + 실시간 애니메이션 에디터(`CakeEditor`).

외부 런타임·DLL·WebView 없이 Windows OS 기본 DLL만 사용하는 단일 실행 파일로 동작합니다.

## 캐릭터

- **개떡이 (`Gaetteok`)**: 밝은 아이보리 크림 모찌 톤(`#FDF7F4`), 처진 강아지 귀, 하늘색 목걸이, 일자(`—`) 입, 짧은 꼬리
- **독냥이 (`Doknyang`)**: 짙은 차콜 블랙 고양이, 한쪽 끝이 접힌 비대칭 긴 귀, 빨간 목걸이, `:3` 입, S자 긴 꼬리
- **입체 음영 & 표정**: 머리 캐스트 섀도우·3D 음영·내부 컨투어 림(귀·팔 포함)을 적용했으며, 벌린 웃는 입(`:D`)과 찡그린 눈(`>_<`) 표정을 지원합니다.
- **액세서리 (`Accessory` 메뉴)**: 꺾인 3D 원뿔형 산타 모자(`Santa Hat`), 머리 위 새싹(`Sprout`), 그리고 5-캡슐 3D 입체 천사 날개(`Wings`, ON 시 고속 이동에서 달리기 대신 날아다니기)를 지원합니다.

## 주요 모션 & 기능

1. **이동**:
   - 날개 OFF: 2족 걷기(`Walk`) 및 고속 달리기(`Run`, 뒤편에 반투명 애니 스타일 먼지 구름 이펙트)
   - 날개 ON: 고속 이동 시 날개를 퍼덕이며 날아다니기(`Fly`, 먼지 구름 없음)
   - 최대 속도 무제한 추적, 정지 시 `0.5s` 후 커서를 바라본 채 원호 횡이동(`Stroll`)으로 우측 상단 사선 위치(`D_REACH = 41.8`)에 자리잡은 뒤 Idle 전환
   - 마우스 휠 스크롤(정/역방향 회전) 및 가운데 버튼(Middle Button) 드래그(방향성 앞구르기): `Roll`
2. **클릭 / 드래그 / 공 굴리기**:
   - 좌/우클릭 즉시 펀치(`PunchLeft`/`PunchRight`), 가운데 클릭 양손 펀치(`PunchBoth`) — 이동 중 상체 레이어 블렌딩 및 클릭 좌표 정밀 타격
   - 커서 드래그(`>= 220ms` & `> 16px` 이동): `DragPush`
   - 장난감 공 드래그: 양손으로 공 중심을 밀며 이동(`ToyPush`, 3D Z-버퍼 가림 처리)
3. **Shake Gently** (부드럽게 흔들기, 3종 랜덤):
   - 좁은 반경 360° 턴(`GentleSpin`), 엉덩이 흔들기(`ButtWiggle`), 유저를 향해 가로 눕기 파닥거리기(`BellyFlutter`)
4. **Shake Hardly** (세게 흔들기):
   - 어지러운 눈으로 2바퀴 회전 후 쓰러졌다가 일어나 양손을 머리에 올리고 도리도리(`SpinFall`)
5. **Idle 5종 & 기지개/머리긁기**:
   - ① 앉아서 갸웃거리기(`IdleSitTilt`)
   - ② 앉아서 두 번 끄덕이기(`IdleSitNod`)
   - ③ 무릎 껴안고 까딱거리기(`IdleHugKnees`)
   - ④ 옆으로 누워 쉬다 곁눈질하기(`LieSide`, `10.9s`, 제자리로 걸어가서 눕기 전환)
   - ⑤ 배 깔고 엎드려 다리 흔들기(`IdleProneKick`, 제자리로 걸어가서 엎드리기 전환)
   - `16~30s` 무작위 간격으로 Idle 전환 시 각 `8%` 확률로 기지개+하품(`IdleStretch`) 또는 머리 긁기(`IdleScratch`) 1회 실행
   - 5분(`300s`) 연속 정지 후 수면 시간대 가중 `40~70%` 확률로 옆으로 누워 눈 감고 잠들기(`Sleep`) 진입
6. **저작권 프리 자체 합성 효과음 12종**:
   - 외부 샘플이나 코덱 의존성 없이 100% 절차적 DSP로 합성한 24 kHz WAV 12종 내장
   - 볼륨 변경 시 동물의 숲 주민 스타일 말소리(`meow1~4`, 직전 중복 방지) + `&*%$♡!` 말풍선 + 웃는 입(`:D`)
   - 좌/우/양손 펀치 버블 팝(좌클릭 피치업, 양손 장3화음 동시 팝), 기지개 하품(`yawn`), 머리 긁기 뽀드득 창문 닦기(`scratch`), `꺄하하~` 웃음(`purr`), 어지럼 쓰러짐+기상(`fall`)
7. **상호작용 & 편의 기능**:
   - 장난감 공 6종(털실공·테니스공·사과·도토리·축구공·조개), 근접 Idle 킥(`ToyKick`) & 테두리 빠른 킥(`RimKick`), 멀티모니터 코너 구멍 낙하 및 중앙 리스폰
   - **타이핑 중 자동 반투명화**: 키보드 훅 없이 Windows 공식 `GetLastInputInfo`로 동작 (키 입력을 전혀 읽거나 기록하지 않음, 트레이 메뉴에서 ON/OFF 가능)
   - **기본 설정**: 개떡이 · White 아웃라인 · 액세서리 없음 · 크기 100% · 볼륨 50%(`0% / 25% / 50% / 75% / 100%`) · 털실공 · 타이핑 중 반투명 ON
   - 실시간 2족 보행 애니메이션 스튜디오(`CakeEditor.exe`, 귀·꼬리 포함 10-본 드래그 & `%LOCALAPPDATA%\CakeCursor\custom_anim.json` 핫리로드)

## 빌드 방법 (Windows MSVC 권장)

백신 오탐(특히 MinGW `gnu` 런타임 기반 ML 오탐)을 방지하기 위해 **Microsoft MSVC (`x86_64-pc-windows-msvc`)** 빌드를 권장합니다.

### GitHub Actions 자동 빌드 (권장)
- 이 저장소의 `main` 브랜치에 푸시하거나 GitHub `Actions` 탭에서 **Build Windows MSVC Release → Run workflow**를 실행하면, Microsoft `windows-latest` 환경에서 자동으로 MSVC 빌드 및 스모크 테스트 후 `CakeCursor_Windows_x64.zip`과 `SHA256SUMS.txt` 아티팩트를 생성합니다.
- `v1.0.0` 형태의 태그를 푸시하면 GitHub Releases에도 자동 첨부됩니다.

### 로컬 직접 빌드
```powershell
# MSVC 툴체인 권장 (Visual Studio C++ Build Tools 설치 필요)
cargo build --release --locked --target x86_64-pc-windows-msvc --bins
```

## Credits

- Based on Original Project by Bitan Paul (`@bitan_builds` — https://x.com/bitan_builds/)
- Copied & Edited with Gemini Neon on Anti Gravity
- Enhanced & Polished by MiroseV & ReGenBot 03
- MiroseV (https://github.com/MiroseVenner)
- RGB03 (https://regenbot.tistory.com/)
