# KS 기계요소·형강 라이브러리 내장 데이터

이 폴더의 두 TSV 는 CADCraft 포크(`feat/multiplot-v2` 전용)의 `ksparts` 명령이 `include_str!` 로
바이너리에 내장하는 정적 데이터입니다. 런타임에 네트워크를 쓰지 않습니다.

## fasteners.tsv — KS 기계요소(체결류) 320행

- **출처**: Longze Engineering, *Fastener Standards Data* v1.1.0 (2026-12-01), CC BY 4.0
  - <https://github.com/w1372068887-pixel/longze-fastener-data> (커밋 `8ad5125516825b569c2c1e4d08ab4380f5602e83`)
  - <https://lz-engineering.com/open-data/> · DOI `10.5281/zenodo.23610421`
  - 라이선스 전문: CC BY 4.0 (<https://creativecommons.org/licenses/by/4.0/>)
- 원본은 16규격 872레코드(등급·마감별 중복 포함). 이 파일은 KS 관련 5종(육각볼트·육각너트·평와샤·스프링와샤·렌치볼트)의
  표준별 JSON(`standards/*.json`, v1.1.0)과 CSV 에서 **규격·계열·호칭별 1행**으로 정규화했습니다(등급 중복 제거).
- 계열:
  - `ks` = KS 부속서(DIN 계열): 육각볼트 KS B 1002 부속서(DIN 931/933), 육각너트 KS B 1012 부속서(DIN 934),
    평와샤 KS B 1326 부속서(DIN 125-A), 스프링와샤 KS B 1324(DIN 127-A), 렌치볼트 KS B 1176(DIN 912).
  - `iso` = ISO 대변: ISO 4014/4017·ISO 4032·ISO 7089·ISO 4762. 스프링와샤(KS B 1324)는 대응 ISO 표준이 없어
    두 계열 모두 같은 DIN 127-A 표를 씁니다.
- **KS 부속서 vs ISO 대변(`s`) 차이** — 원본 `din-931.json` 의 `s_din_931`/`e_din_931` 와
  `din_931_s`/`iso_4014_s` 항목을 적용했습니다: M10 17↔16, M12 19↔18, M14 22↔21, M22 32↔34.
  원본 `iso-4017.json`·`iso-4032.json` 은 M22 의 `s` 가 32 로 되어 있어, 같은 데이터의 `iso_4014_s`=34·`iso_4014_e`=37.72 로
  ISO 행을 바로잡았습니다(육각볼트·육각너트 모두).
- 평와샤 두께 `h` 는 CSV 에 수록된 호칭은 CSV 의 `thickness_mm` 을, 그 밖의 호칭은 JSON `h_min`/`h_max` 평균을 씁니다.
- 육각너트 높이 `k`(=m)는 JSON `m_min`/`m_max` 평균, 육각볼트·너트 로컬 `e` 는 `e_min`(부속서는 DIN 값)입니다.
- 열: `kind series size d p s e k r da dw dk depth d1 d2 h` (단위 mm, 빈칸 = 해당 없음)
  - `k` = 볼트 머리 높이 / 너트 높이(m) / 렌치볼트 머리 높이, `depth` = 렌치볼트 육각구멍 깊이(`w_min`),
    `dk` = 렌치볼트 머리 지름, `d1`/`d2`/`h` = 와셔 안지름/바깥지름/두께.

## hbeam.tsv — KS D 3502 H형강(및 I형강) 122행

- **출처**: <https://utilunit.com/ko/jis-h-beams/> (KS D 3502 / JIS G 3192 치수·중량표), 2026-12-24 직접 파싱.
- 122행 = H형강 102(HW 39 · HM 29 · HN 34) + I형강 20. `group` 은 `HW`/`HM`/`HN`/`I`.
- 열: `name group H B t1 t2 r_ks r_jis area_jis weight_ks weight_jis` (mm, cm², kg/m, 빈칸 = 원본 미수록)
  - `r_ks`/`weight_ks` 는 원본의 KS 필릿 반지름·KS 단위중량, `r_jis`/`area_jis`/`weight_jis` 는 JIS 열입니다.
  - H형강 행의 단면적은 KS 필릿 `r` 로 공식 `A = 2·B·t2 + (H − 2·t2)·t1 + (4 − π)·r²` 를 계산합니다
    (이 값 × 0.785 가 원본 `weight_ks` 와 전 102행 0.5% 이내 일치). 원본 `area_jis` 는 JIS 필릿 기준이라
    KS 필릿과 다른 행에서 최대 약 3% 차이가 나므로 그대로 쓰지 않습니다.
  - 단위중량은 원본 `weight_ks`(없으면 `weight_jis`)를 쓰고, 둘 다 없으면 `A(cm²) × 0.785` 로 계산합니다(표시에 `계산` 표기).
  - I형강은 플랜지 경사(테이퍼)가 있어 공식이 맞지 않으므로 원본 `area_jis`·`weight_jis` 를 그대로 씁니다.

## 2차 패치 — 강재 단면 4종 (`angles.tsv`, `channel.tsv`, `flatbar.tsv`, `tube.tsv`)

`ksparts` 2차 패치가 추가한 L형강·ㄷ형강·평철·각관 표입니다. 모두 `include_str!` 로 내장하며 런타임 네트워크를 쓰지 않습니다.
표 값은 2026-12-24 에 공개 규격표에서 받아 적었고, 아래 공식 KS 원문(국가표준종합정보센터 e나라 표준인증, 로그인·DRM 없이 StreamDocs 로 열람)과 대조할 수 있게
규격 번호를 함께 적었습니다.

| 표 | 행 수 | 내용 | 적용 규격 |
|---|---|---|---|
| `angles.tsv` | 53 (등변 40 + 부등변 13) | L형강(ㄱ형강) `L-A×B×t`, `r1`(뿌리 필릿), `r2`(끝 필릿) | KS D 3502 / JIS G 3192 |
| `channel.tsv` | 16 | 경사두께 ㄷ형강(찬넬) `ㄷ-H×B×t1×t2`, `r1`, `r2`, 플랜지 경사 | KS D 3502 / JIS G 3192 (표 12) |
| `flatbar.tsv` | 125 | 평철(평강) `FB-폭b×두께t` | KS D 3052 / JIS G 3194 |
| `tube.tsv` | 77 (정사각 45 + 직사각 32) | 일반 구조용 각형 강관 `□-H×B×t`, 모서리 `r_out`/`r_in` | KS D 3568 / JIS G 3466 |

### 출처와 검증

- **`angles.tsv`** — <https://excone.co.kr/등변앵글-규격표/> (등변 40종), <https://excone.co.kr/부등변앵글-규격표/> (부등변 13종).
  KS D 3502·JIS G 3192 표준 단면이며 `r1`·`r2`·단면적·단위중량을 그대로 옮겼습니다.
  - 단면적 검산식(전 53행 0.03% 이내 일치): `A(mm²) = t(A + B − t) + 0.2146·(r1² − 2·r2²)`
  - 단위중량: `A(cm²) × 0.785` (7.85 g/cm³). 예: L-75×75×6 → 8.727 cm², 6.85 kg/m.
  - 공식 원문(KS D 3502:2022, 2022-12-27 최종개정확인):
    <https://www.standard.go.kr/KSCI/standardIntro/getStandardSearchView.do?ksNo=KSD3502> → `고시원문 보기`
- **`channel.tsv`** — <https://excone.co.kr/ㄷ형강-채널-규격표/> (KS D 3502 표준 단면 16종), JIS G 3192:2014 표 12 와 교차 확인
  (sakutto-jis.com, sekidou-kouhan.com).
  - **플랜지 경사**: 경사두께 ㄷ형강의 안쪽 플랜지 면은 웨브와 **95°** (수평에서 5°, 기울기 `tan 5° = 8.749%`)로 전 치수 공통입니다.
    `slope_pct` 열에 8.749 로 저장했고, `t2` 는 웨브 안쪽 면에서 `(B − t1)/2` 위치의 플랜지 두께입니다(그래서 경사 플랜지의 평균 두께).
  - 단면적 검산식(전 16행 0.02% 이내 일치): `A(mm²) = H·t1 + 2·t2·(B − t1) + 0.349·(r1² − r2²)`
  - 예: ㄷ-150×75×6.5×10 → 23.71 cm², 18.6 kg/m.
- **`flatbar.tsv`** — <https://excone.co.kr/flat-bar-spec-ks-d-3052/> (JIS G 3194 표 6 표준 두께×폭 예시 84종) 에
  <https://eundori.com/평철-규격-단위중량표/> 의 국내 유통 치수(두께 3·28·32 mm 등 41종)를 더해 **합집합 125종** 으로 정리했습니다.
  - `단면적 = b·t/100 cm²`, `단위중량 = 0.00785·b·t kg/m` (7.85 g/cm³).
  - 이름은 지시서대로 `FB-폭b×두께t` (`FB-100×9`) 표기이며, 현장 표기 `FB-9×100`(두께×폭)도 조회 시 받아 줍니다.
  - 표에 없는 치수는 **사용자 치수**로 `b`(폭)·`t`(두께)를 직접 받을 수 있습니다(JIS G 3194 정의: 폭 ≤ 500 mm, 두께 ≤ 100 mm).
- **`tube.tsv`** — <https://excone.co.kr/각파이프-규격표/> (KS D 3568 / JIS G 3466 정사각·직사각 각형 강관).
  - **모서리 반지름 규약**: KS D 3568 단위중량 계산식이 가정하는 형상대로 **바깥 `r_out = 2t`, 안쪽 `r_in = t`** (두께 중심선 기준 1.5t) 입니다.
  - 단면적 검산식(전 77행 0.4% 이내 일치): `A(mm²) = 2·t·(H + B − 3.287·t)`, `단위중량 = 0.785·A(cm²)`.
  - 예: □-100×100×4.5 → 16.669 cm², 13.1 kg/m.
  - 공식 원문(KS D 3568:2026, 2026-12-10 개정): <https://www.standard.go.kr/streamdocs/view/sd;streamdocsId=72059392008696361>

### 열 정의

- `angles.tsv`: `kind name A B t r1 r2 area_cm2 weight_kg_m` — `kind` = `equal` | `unequal` (mm, cm², kg/m)
- `channel.tsv`: `name H B t1 t2 r1 r2 slope_pct area_cm2 weight_kg_m` — `slope_pct` = 플랜지 안쪽 경사(%)
- `flatbar.tsv`: `name b t area_cm2 weight_kg_m`
- `tube.tsv`: `kind name H B t r_out r_in area_cm2 weight_kg_m` — `kind` = `shs`(정사각) | `rhs`(직사각), `H` = 긴 변, `B` = 짧은 변

데이터 생성 스크립트(표 원문 내장)는 레포 밖 `/workspace/.work-ks-parts-data/build_ks_sections_data.py` 에 둡니다.

## 3차 패치(v3) 데이터 — 원형 강관 · 환봉/육각봉 · 특수 볼트/너트 · 홀/탭

데이터 생성 스크립트는 레포 밖 `/workspace/.work-ks-parts-data/build_ks_v3_data.py` 에 둡니다.
모든 표는 2026-12-25 공개 규격표·제조사 자료를 대조해 정리했고, DRM 이 걸린 유료 PDF(KS 원문 PDF·JIS 원문 PDF)는
재배포하지 않았습니다. 아래 "미확인/주의" 항목을 먼저 읽어 주세요.

### pipe.tsv — 원형 강관 70행 (SPP 17 + STK/SGT 53)

- **출처**: KS D 3507 배관용 탄소강관(SPP, 구 JIS G 3452 SGP) 표는 excone.co.kr·drain.kr·주연스틸·신한철강 공개 규격표,
  KS D 3566 일반구조용 탄소강관(구 STK400 → 현행 SGT275) 표는 excone.co.kr·앤에스·jooyeonsteel 공개 규격표를 대조했습니다.
- 열: `kind name label od t area_cm2 weight_kg_m` — `kind` = `spp` | `sgt`, `name` = `SPP-15A` / `STK-48.6×2.3`,
  `label` = 참고 호칭(`15A`, 구조용은 빈칸), 단위 mm·cm²·kg/m.
- **단위중량은 공식 값 `0.02466·t·(D − t)` kg/m 를 3자리로 반올림**해 싣고, `단면적 = π·t·(D − t)/100 cm²`
  (검산 `단면적 × 0.785` 일치, 전 70행 0.5% 이내).
- **카탈로그 이상치 보고(솔직 메모)**: 유통 표에서 SPP `15A 1.25`(공식 1.24), `25A 2.45`(2.46), `65A 6.34`(6.54)처럼
  공식값과 0.1~0.2 kg/m 어긋나는 행이 보였습니다(일부 표가 구 JIS SGP 두께를 혼용). 표는 공식값을 쓰고 그대로 반올림했습니다.
- SPP 는 15A~300A 대표 전 규격(17종), STK/SGT 는 21.7×2.0 ~ 318.5×7.9 의 대표 두께 조합 53종입니다(전 두께 조합 아님).

### roundbar.tsv — 환봉 51 + 육각봉 35 = 86행

- **출처**: KS D 3051(환봉·육각봉) 공개 규격표(excone.co.kr·어진철강). 표준 지름은 단계별(Ø6~Ø200)이며 저탄소강 환봉의
  단위중량 열을 그대로 대조했습니다.
- 열: `kind name d area_cm2 weight_kg_m` — `kind` = `round` | `hex`, `name` = `Ø16` / `HEX-19`, `d` = 지름(환봉) 또는 대변(육각봉) mm.
- 공식: 환봉 `A = π·d²/400 cm²`, 육각봉 `A = 0.866·s²/100 cm²`, `단위중량 = A × 0.785`.
  예: Ø16 → 2.011 cm², 1.58 kg/m · HEX-19 → 3.126 cm², 2.454 kg/m.
- **주의**: 육각봉은 규격표(KS D 3051 / JIS G 3191)의 대표 대변 치수 6~70 mm 중 국내 유통 행만 실었습니다(35종).
  환봉은 Ø6~Ø200 의 표준 단계 지름 전부(51종)입니다.

### special_*.tsv — 특수 볼트/너트 84행 (9개 표)

| 표 | 행 수 | 규격(출처) | 열 |
|---|---|---|---|
| `special_countersunk.tsv` | 10 (M3~M24) | ISO 10642 / JIS B 1194 (구 DIN 7991) 접시머리볼트 90° | `size d p dk k s` |
| `special_roundhead.tsv` | 7 (M5~M20) | DIN 603 (ISO 8677) 둥근머리볼트(사각목) | `size d p dk k v f` |
| `special_setscrew.tsv` | 10 (M3~M20) | KS B 1028 / ISO 4026~4029 (구 DIN 913~916) 무두볼트(육각구멍) | `size d p s t dp dz` |
| `special_threadedrod.tsv` | 16 (M3~M64) | DIN 975 / DIN 976-1 전산볼트 | `size d p kg_m` |
| `special_eyebolt.tsv` | 10 (M6~M24) | DIN 580 아이볼트(카탈로그 개당 중량 포함) | `size d p d2 d3 d4 e h k l mass_pc` |
| `special_anchor.tsv` | 5 (M8~M20) | 웨지 앵커 공개 제조사 자료(솔바행거·굿나잇몰) | `size d nut_s insert_depth hole_depth` |
| `special_flangenut.tsv` | 8 (M5~M20) | ISO 4161 (DIN 6923 / EN 1661) 플랜지너트 | `size d p s e dc dw m c` |
| `special_capnut.tsv` | 9 (M5~M20) | DIN 917 캡너트 | `size d p s e dw h t w` |
| `special_wingnut.tsv` | 9 (M4~M16) | DIN 315 나비너트 | `size d p d2 d3 e g1 m h` |

- **개당 중량**: 표에 카탈로그 값이 있는 아이볼트(`mass_pc`)·전산볼트(`kg_m`)는 표값을 쓰고, 나머지는 공식 치수로 계산한
  **근사값**(7.85 g/cm³, 모서리·모따기·나사산 제외)입니다. 화면·BOM 의 중량은 이 근사값임을 감안하세요.
- **주의(제조사·규격 차이)**: 렌치볼트 카운터보어는 JIS B 1176 발췌값을 쓰는데 DIN 974-1 은 지름이 0.5~1 mm 더 큽니다.
  웨지 앵커는 제조사 공개 치수(5종)만 실었고 규격 표준이 아닙니다. 무두볼트는 평면(평면형) 기준이며 끝 모양(평면·뭉툭·뾰족)별 행은 나누지 않았습니다.

### holes.tsv — 홀·탭 75행

- 열: `kind size d p drill a b c` — `kind` = `mtap` | `pipetap` | `clearance` | `cbore` | `csink` | `slot`.
  - `mtap` 17행 (M3~M36): `d` 공칭, `p` 피치, `drill` = 탭 드릴(= d − P, 절삭탭). 출처 KS B 0201 / ISO 965 6H 공개 표.
  - `pipetap` 9행 (1/8~2inch): `d` 기준 외경, `p` 피치, `drill` = PT(테이퍼) 드릴, `a` = PF(평행) 드릴. 출처 KS B 0222 / JIS B 0203 공개 표.
  - `clearance` 15행 (M3~M30): `d` 볼트 지름, `a` = 정밀, `drill` = 보통, `c` = 거친 관통홀(ISO 273).
  - `cbore` 15행 (M3~M30): `drill` = 보통 관통홀, `a` = 카운터보어 지름, `b` = 깊이 (JIS B 1176 발췌, ISO 4762 머리 기준).
  - `csink` 10행 (M3~M20): `drill` = 보통 관통홀, `a` = 싱크 지름(ISO 10642 이론 머리 지름, 90°), `b` = 깊이, `c` = 90(각도°).
  - `slot` 9행 (M12~M30): `a` = 폭, `b` = 짧은 장공 전장, `c` = 긴 장공 전장 (EN 1090-2 표 11 / AISC 360 표 J3.3M).
- **주의**: PT/PF 드릴 지름은 규격판·제조사에 따라 ±0.2 mm 차이가 있습니다. 장공은 구조용 볼트 장공만 실었고(기계용 장공은 표준이 없음)
  상업용 장공 치수는 싣지 않았습니다.

## 4차 패치(v4) 데이터 — KS 기계요소 (O링·홈 · 깊은 홈 볼 베어링 · 평행 키 · 리테이닝 링)

모든 표는 2026-12-25 공개 규격표·제조사 자료를 대조해 정리했고, DRM 이 걸린 유료 PDF(KS·JIS 원문 PDF)는 재배포하지 않았습니다.
표에 없는 호칭은 그대로 오류로 알려 줍니다(임의 보간 없음). 치수 단위는 mm, 중량은 공식 치수로 계산한 근사값입니다.

### o_ring.tsv — O링 & 홈 36행 (P 25 + G 11) — v5.2에서 S 18 + AN 48 추가 → 102행 — v5.4에서 전 호칭 확장 → 618행 (P 137 · G 56 · S 76 · AN 349)

- **출처**: O링 호칭 KS B 2805(JIS B 2401) P·G 시리즈, 홈 치수 KS B 2799 / JIS B 2401 홈 표 —
  protorfq.com "O링 홈 규격표", m.blog.naver.com/hughsfactory "KS B 2805 오링 규격표", excone·makeit 공개 표를 대조했습니다.
- 열: `size series d1 cs d bore groove_w t_plane`
  - `size` = 호칭(P-22A, G-70 …), `series` = `P`(운동·고정용) 또는 `G`(고정용), `d1` = 안지름, `cs` = 단면 지름(굵기),
  - `d` = 적용 축 지름(홈 바닥 쪽), `bore` = 적용 구멍 지름, `groove_w` = 홈 폭, `t_plane` = 평면(축 방향 얼굴) 홈 깊이.
  - 원통면(피스톤·로드) 홈 깊이는 표에서 `(bore − d) / 2` 로 계산합니다(예: P-22A → 3.0 mm).
- **사용자 선정 도구와의 차이(솔직 메모)**: `mr-leeeee/oring` 저장소의 `o_ring_selector.py` 는 ISO 3601 치수와
  `홈 폭 = CS + 2 × 벽 여유`(벽 여유 정적 0.05 mm, 동적 0.10 mm/쪽), `홈 깊이 = CS × (1 − 압축률)`(기본 0.25, 권장 0.20~0.30)를 씁니다.
  이 표의 홈 폭·깊이는 **규격 표값**(예: P-22A CS 3.5 → 홈 폭 4.7, 평면 깊이 2.7)이며, 두 값의 차이는 팔레트 요약 줄에 나란히
  보여 줍니다(예: 자체 선정식 홈 폭 3.6 · 깊이 2.625 vs 규격표 4.7 · 2.7). 도면에는 규격 표값을 그립니다.
- 호칭은 대표 36종(축 Ø3~200)만 싣고, P 계열은 ~P-100, G 계열은 ~G-200 까지입니다. 중간 호칭 전체는 아닙니다.

### bearing.tsv — 깊은 홈 볼 베어링 33행 (60/62/63 계열 각 11)

- **출처**: KS B 2023(ISO 15) 경계 치수 — boltnote.net 단열 깊은홈볼베어링 표, excone.co.kr 볼 베어링 규격표, NSK 카탈로그 공개 표를 대조했습니다.
- 열: `size series d D B` — 호칭(6000~6310, d 10~50 mm), 계열(60/62/63), 안지름 d, 바깥지름 D, 폭 B.
- **도시용 볼(구) 근사**: 볼 지름 `0.30·(D − d)`, 개수 `π·(d+D)/2 ÷ (1.7·볼지름)` 을 짝수로 반올림, 최소 6개.
  실제 제조사 보유 볼 수·볼 지름과는 다를 수 있는 **도식 값**이며, 6204 의 경우 8개 Ø8.1 mm 로 실제와 같은 8개가 나옵니다.
- 개당 중량 ≈ `π/4·(D² − d²)·B × 0.65 × 7.85e-6 kg` (링·볼 체적 충전율 0.65 가정). 6204 → 0.1015 kg (카탈로그 0.106 kg 근처).

### key.tsv — 평행 키·키홈 26행 (축 Ø6~500)

- **출처**: KS B 1311(JIS B 1301 · DIN 6885-1 보통형) 공개 표 — protorfq.com 키홈 규격표, excone.co.kr 평행키 키홈 규격표, step3d.app 키·키홈 규격표를 대조했습니다.
- 열: `size d_min d_max b h t1 t2 l_min l_max`
  - `size` = 키 `b×h`, 적용 축 지름 `d_min` 초과 ~ `d_max` 이하, `b` 폭, `h` 높이, `t1` 축 홈 깊이, `t2` 허브 홈 깊이, `l_min~l_max` 권장 키 길이 범위.
- **키 길이**: 표준 길이 계열(6, 8, 10, 12, 14, 16, 18, 20, 22, 25, 28, 32, 36, 40, 45, 50, 56, 63, 70, 80, 90, 100, … 400)에서
  `1.4 × d_max` 에 가장 가까운 값을 권장 범위 안에서 고릅니다(예: 8×7 → L 40). 범위를 벗어나면 Warn, 0 이하면 오류입니다.
- 도면은 A형(양단 둥금) 키로 그리고, 개당 중량 ≈ `b·h·(L − 0.215·b) × 7.85e-6 kg` (둥근 끝 체적 보정).
- 키 홈 상면 틈 `t1 + t2 − h` 는 전 행에서 0.1~0.6 mm 로 표준 여유가 있습니다(예: 8×7 → 0.3 mm).

### snapring.tsv — 리테이닝 링(스냅링) 28행 (축용 S 15 + 구멍용 R 13)

- **출처**: KS B 1336 C형 멈춤링(JIS B 2804:2010 / DIN 471·472 대조) — excone.co.kr C형 멈춤링 규격표(KS B 1336 과 JIS B 2804 차이 포함),
  protorfq.com, DIN 471/472 공개 표(HC·노름토리알)를 대조했습니다.
- 열: `size type d1 t d3 a b d5 d2 m n`
  - `type` = `S`(축용) | `R`(구멍용), `d1` = 호칭(축 지름 / 구멍 지름), `t` = 링 두께,
  - `d3` = 자유 상태 지름(축용은 안지름, 구멍용은 바깥지름), `a` = 러그 높이(최대), `b` = 링 폭(근사), `d5` = 러그 구멍 지름(최소),
  - `d2` = 홈 지름, `m` = 홈 폭, `n` = 끝면에서 홈까지 최소 거리.
- **주의(KS vs JIS → 솔직 메모)**:
  - 두께 `t`·홈 폭 `m` 은 JIS B 2804:2010 쪽 표값을 썼습니다(예: 40 → t 1.75 / m 1.90). KS B 1336 은 일부 호칭에서 40 → 1.8 / 1.95, 50 → 2 / 1.95 처럼 차이가 보고됩니다.
  - 러그 형상 `a`·`b`·`d5` 는 DIN 471/472 표값입니다(KS·JIS 표에서 확인되지 않은 호칭은 싣지 않았습니다 — 32·48·52·62·80·100 등).
  - 구멍용 25 호칭의 자유 지름 d3 은 KS 표값 26.5 를 썼습니다(JIS 26.9).
- 개당 중량 ≈ `2π·r_m·b·t × 0.88 × 7.85e-6 kg` (링 띠 근사, 개구부·러그 보정 12 %).
- 도면 러그 구멍 위치·러그 폭은 `a`·`b`·`d5` 에서 계산한 도식 형상이며, DIN 471/472 의 `d4`(러그 바깥 지름)를 그대로 그리지는 않습니다.

### 기계요소 공통 (BLOCK · ATTRIB · BOM)

- `CATEGORY` 속성·블록 이름 접두는 `기계요소` / `KSP_MECH_…` 이며 `ksbom` 집계에서 제외되지 않습니다(제외는 `홀·탭` 뿐).
- 8개 속성(KS_STD · CATEGORY · PART_NAME · SPEC · LENGTH · MATERIAL · UNIT_MASS · MASS)을 그대로 씁니다.
  - O링 `PART_NAME` = `O링 P (정적)` 처럼 계열과 **정적/동적** 사용 조건을 담습니다(예: 정적 → 벽 여유 0.05 mm/쪽, 동적 → 0.10 mm/쪽).
  - 볼 베어링 `LENGTH` = 폭 B, 평행 키 `LENGTH` = L, 스냅링 `LENGTH` = 두께 t, O링 `LENGTH` = 0.
- 기본 재질은 팔레트 버튼에서 O링 `NBR`, 볼 베어링 `SUJ2`, 평행 키 `S45C`, 스냅링 `SK5` 로 채웁니다(재질 목록에 추가).

## 5차 패치(v5) — 상세도(DIMLFAC) · 설계 계산기 6탭 (`bearing_rating.tsv`; v5.15 에서 스프링 탭 추가)

### bearing_rating.tsv — 깊은 홈 볼 베어링 기본 정격하중 33행

- **출처**: NSK *Rolling Bearings Catalogue* 의 Single-Row Deep Groove Ball Bearings 표(bearing tables C045–C047),
  nsk.com 제품 페이지(6010 · 6210 · 6310), NSK High Performance Standard Bearings(NSKHPS) 표를 2026-12-25 대조했습니다.
  v4 `bearing.tsv` 와 같은 호칭 33종(6000~6310)입니다.
- 열: `size Cr_kN C0r_kN` — `Cr` 기본 동정격하중, `C0r` 기본 정정격하중 (kN).
  - 예: 6204 → Cr 14.1 kN, C0r 6.6 kN · 6308 → 45.0 / 24.0 kN · 6310 → 68.0 / 38.5 kN.
- **주의**: 제조사·내부 설계(볼 수·재질·등급)에 따라 카탈로그 값이 조금씩 다릅니다(예: NSKHPS 계열은 6204 를 13.4 kN).
  설계 확정 전 사용 베어링 제조사 표로 확인하세요. 계산기에서 `C`·`C0` 를 직접 입력해 덮어쓸 수 있습니다.

### 설계 계산기 공식 (`calc.rs` · 명령 `kscalc`; v5.15 스프링 탭 포함 7탭)

모든 탭의 판정은 공통으로 **안전율 n ≥ 1.2 → OK, 1.0 ≤ n < 1.2 → 주의, n < 1.0 → NG** 입니다.
허용응력·정격하중은 설계 기준·하중 조건에 따라 달라지므로 입력으로 덮어쓸 수 있고, 프리셋 값은 참고용입니다.

| 탭 | 입력 | 계산 |

|---|---|---|
| 1 · 볼트 체결력 | 호칭 M3~M36(v1 `fasteners.tsv`), 강도등급 4.8/8.8/10.9/12.9(ISO 898-1)·A2-70/A4-80(ISO 3506-1 스텐 참고값), K(기본 0.20), T(N·m) 또는 F(kN), 전단하중 V(kN), 전단면 수 | `As = π/4·((d2+d3)/2)²` (d2 = d−0.64952P, d3 = d−1.22687P, ISO 898-1), `T = K·F·d`, `σt = F/As`, `τ = V/(m·As)`, `σvm = √(σt²+3τ²)`, `n = Re/σvm` (Re: 4.8 320, 8.8 M16 이하 640·M16 초과 660, 10.9 900, 12.9 1080, A2-70 450, A4-80 600 MPa) |
| 2 · 축 설계 | P(kW), N(rpm), M(N·m), 재질 프리셋(SM45C 정·반복 66·44, SCM440 126·84, SUS304 39·26, SUS316 39·26*, SS400 47, SS400 반복 31* MPa) 또는 τa, 선정 축경 d | `T = 9550·P/N`, `Te = √(T²+M²)`, `d_min = ∛(16·Te·1000/(π·τa))`, `τ = 16·Te·1000/(π·d³)`, `n = τa/τ` |
| 3 · 평행 키 | T(N·m), 축경 d, 키 규격(v4 `key.tsv` 자동 조회 또는 직접), L, 허용 τa·σa(S45C 정하중 66·115, 반복 44·76, SS400 47·82, SUS304 39·68*·반복 26·45* MPa) | `Ft = 2T/d`, `τ = 2T/(d·b·L)`, `σb = 4T/(d·h·L)` (접촉 높이 h/2), `L_min = max(2T/(d·b·τa), 4T/(d·h·σa))` |
| 4 · 베어링 수명 | 호칭(6000~6310), C·C0(kN, `bearing_rating.tsv` 기본값), Fr·Fa(kN), 등가하중 P 직접 입력 가능, 하중계수 fd(1.2), N(rpm), 목표 수명 h | 깊은 홈 볼: `Fa/C0` 표(0.014~0.56, e 0.19~0.44·Y 2.30~1.00 보간)에서 `Fa/Fr ≤ e` 면 `P = Fr`, 아니면 `0.56·Fr + Y·Fa`; `Pd = fd·P`; `L10 = (C/Pd)³` (10⁶회), `L10h = 10⁶/(60N)·L10` |
| 5 · 평기어 | 모듈 m(KS B ISO 54 제1계열), z1·z2, 압력각 α(20°), 이폭 b, T1(N·m, 선택), 허용 굽힘 σa(S45C 반복 76, 정하중 115, SCM440 145, SUS304 45, GC200 주철 반복 40*, MC나일론 수지 25* MPa) | `d = m·z`, `da = m(z+2)`, `df = m(z−2.5)`, `db = d·cosα`, `a = m(z1+z2)/2`, `i = z2/z1`, `p = πm`; Lewis `σ = Ft/(b·m·Y)`, `Y = 0.484 − 2.87/z` (20° 표준 치형 근사) |
| 6 · V벨트 | 형 M/A/B/C(KS M 6535: M 10.0×5.5·피치폭 8.0·최소 50, A 12.5×9.0·9.2·71, B 16.5×11.0·12.5·125, C 22.0×14.0·16.9·200 mm), D1·D2, C 또는 L, N1(rpm) | `L = 2C + π(D1+D2)/2 + (D2−D1)²/(4C)`; L 에서 C 해석 시 `b = L − π(D1+D2)/2`, `C = (b + √(b²−2(D2−D1)²))/4`; `θ1 = 180° − 2·asin((D2−D1)/(2C))`; `v = π·D1·N1/60000` m/s; `i = D2/D1`; `N2 = N1·D1/D2` |
| 7 · 스프링 (v5.15) | 종류 압축·인장·비틀림, 재질 프리셋(`cmd::spring::Material`: SWP-B/A·SWC·SUS304-WPB·SUP9/10·PBW·custom), 선경 d, 평균코일지름 D(D2/D1 변환), 유효권수 Na, 압축 `L0`·양단 형식(`closed_ground` Nt=Na+2, `closed` Nt=Na+2, `open` Nt=Na+1)·처짐 δ 또는 하중 P, 인장 초기장력 Fi·처짐 δ 또는 P, 비틀림 각도 θ·E(GPa)·σa | **압축(KS B 2402 · `cmd::spring` 재사용)**: `k = G·d⁴/(8·D³·Na)`, `Hs = (Nt+1)·d`, `K = (4C−1)/(4C−4)+0.615/C`, `τ = K·8·P·D/(π·d³)`, `n = τa/τ`, 좌굴 `L0/D ≤ 4`, `τa = 0.45·σb`(정적, 참고값, `tauA` 로 덮어쓰기). **인장**: `k = G·d⁴/(8·D³·Na)`, `P = Fi + k·δ`, `τ = K·8·P·D/(π·d³)`, `n = τa/τ` — 후크부 굽힘·비틀림 응력은 별도 검토(참고값). **비틀림**: `kθ = E·d⁴/(64·D·Na)` (N·mm/rad, `/°` 병기), `M = kθ·θ`, `σ = Ki·32·M/(π·d³)`, `Ki = (4C²−C−1)/(4C(C−1))`, `n = σa/σ`; E 프리셋(강선 206·SUS 193·PBW 110 GPa)과 `σa = 0.50·σb` 는 참고값 |

- **평기어 표준 표기**: 모듈 계열은 KS B ISO 54(제1계열 1~50 18종이 일치하고, 0.5·0.8 은 소형 기어용 관용 추가값),
  표준 기준 래크 치형은 KS B ISO 53(압력각 20°, 이끝 1m, 이뿌리 1.25m, 틈새 0.25m)입니다. 평기어 계산 탭의 제목은
  `KS B ISO 54 / KS B ISO 53` 을 표시합니다. (KS B 1403 은 폐지된 구 V벨트 설계기준이고 KS B 0204 는 미터 가는나사 규격이라 쓰지 않습니다.)
  전위(profile shift)·헬리컬 기어는 다루지 않습니다.
- **볼트**: ISO 898-1 의 항복(보증)강도 최소값 Re 를 씁니다(4.8 320, 8.8 640, 10.9 900, 12.9 1080 MPa). 체결력이 0.75·Fy 를 넘으면 주의,
  Fy 를 넘으면 NG 입니다. 전단하중은 볼트 축의 전단면(As 기준)으로 평가한 von Mises 근사입니다.
  - v5.14: **8.8 은 M16 초과에서 ISO 898-1 최소값 Re 660 / Rm 830 MPa 로 자동 전환**되고(M16 이하 640/800 유지), 결과표·요약에 적용된 Re/Rm 과 `M16 초과` 기준을 표시합니다.
  - v5.14: **A2-70(SUS304) Re 450·Rm 700 MPa**, **A4-80(SUS316) Re 600·Rm 800 MPa** 를 추가했습니다. ISO 3506-1 의 **M20 이하 최소값을 옮긴 참고값**이며 제조사 카탈로그 확인을 권장합니다(M20 초과는 주의로 표시).
- **참고값(* 표시)**: v5.14 에서 추가한 축 `SUS316`·`SUS316_fatigue`·`SS400_fatigue`, 키 `SUS304`·`SUS304_fatigue`, 기어 `GC200 주철`·`MC나일론 수지` 값은 모두 **보수적 참고값**입니다 — 설계 확정 전 제조사 카탈로그로 확인하세요.
  키 지압 허용응력 σa 는 허브 재질이 주철·알루미늄이면 더 낮게 잡아야 합니다. 키·기어·축 재질은 key/alias/라벨 이름(`SUS304 (반복)`, `mc나일론`, `GC200` 등)으로도 찾습니다.
- **축**: 최대전단설 상당 비틀림모멘트 `Te = √(T²+M²)` 를 씁니다. 키홈·단차 응력집중 보정(×1.10~1.15)은 포함하지 않으므로
  실무에서는 선정 축경을 한 단계 올려 잡으세요.
- **키**: 지압은 교과서 근사(접촉 높이 h/2)로 계산합니다. KS B 1311 의 허브 홈 깊이 t2(예: 8×7 → 3.3 < h/2 3.5)를 쓰면 지압이 약 6% 커집니다.
- **V벨트**: 감기각 ≥ 120° OK / 90~120° 주의 / < 90° NG, 벨트 속도 ≤ 25 m/s OK / 25~30 주의 / > 30 NG, 풀리 지름 < 최소 호칭지름 주의.
- **스프링(v5.15)**: 스프링 계산기는 `KSCALC` ▸ `스프링` 탭 한 곳으로 모았습니다(기존 `Util ▸ 압축 스프링 설계·계산기...` 메뉴 항목은 제거). `SPRING`/`cspring` 명령과 고급 실형 도면 대화상자는 그대로이고, 스프링 탭의 `상세 도면` 버튼으로 엽니다.
  압축 계산은 `cmd::spring` 의 검증된 함수를 그대로 호출하며(공식 중복 없음), 새 참고값(E, σa, 인장 허용 τa)은 모두 참고값·제조사 카탈로그 확인을 안내합니다.
- **요약표 삽입**: `kscalc` 에 `at: [x, y]` 를 주면 2열 표(항목 | 값, 값은 오른쪽 정렬, 한글 폭 18% 여유)를 KSP 레이어에 낱개 엔티티로 삽입합니다
  (`INSERT` 가 아니므로 `ksbom` 집계에 섞이지 않습니다). 팔레트 버튼은 클릭 위치에 놓습니다.

### 상세도 (`detail.rs` · 명령 `detailview` / `ksdetail`)

- 원본 영역(원: 중심+반지름, 직사각형: 중심+폭·높이) 안의 선·원·원호·폴리라인을 창 경계에서 잘라(clipping) 배율 S 로 확대해
  대상 경계 원/상자 안에 `KSP_DETAIL` 레이어로 복사합니다. 원본 영역에는 지시 원/상자와 라벨(`A`, `B`, …)을,
  대상 경계 아래에는 표제 `"상세 A (2:1)"` 를 그립니다.
- 원본 추출에서 `KSP_DETAIL` · `KSP_DIM` · `KSP_TEXT` 레이어와 치수·문자 엔티티는 제외하므로 상세도를 다시 상세도로 복사하지 않습니다.
  꺼진/동결 레이어의 형상도 건너뜁니다.
- **DIMLFAC 자동 보정**: CADCraft 의 치수 스타일에는 `DimStyle.linear_factor`(DXF DIMLFAC, 그룹 40)와 `Dimension.overrides["linearFactor"]`
  오버라이드가 이미 있습니다(`DIMVARS` 의 `DIMLFAC`·`dim_overrides()`·`linear_factor_in()` 경로로 렌더링에 반영).
  `detailview` 는 현재 치수 스타일을 복사해 `KS_DETAIL_<라벨>_<S:1>`(예: `KS_DETAIL_A_2_1`) 스타일을 만들고
  `linear_factor = 1/S` 로 둔 뒤 현재 치수 스타일(`DIMSTYLE`) 및 헤더 `DIMLFAC` 로 지정합니다.
  따라서 그다음 상세도 위에 그리는 치수는 확대된 길이(예: 실제 10 mm → 도면 20 mm @2:1)를 재더라도 **10** 으로 표시됩니다.
  이미 그려 둔 치수는 자기 스타일을 그대로 유지하고, 치수 스타일을 다시 바꾸면 이후 치수에만 적용됩니다.
- 배율은 숫자(`2`, `5`) 또는 비율 문자열(`"2:1"`, `"5:1"`)로 받습니다. 배율 ≤ 0, 반지름·폭 ≤ 0, 알 수 없는 창 종류는 한국어 오류로 거절합니다.
- 한계: 타원·스플라인·해치·블록 내부(INSERT) 형상은 복사하지 않습니다. 직사각형 창과 원·원호의 교차는 2° 간격 표본으로 잘라
  폴리라인 조각으로 남깁니다(원형 창과 원의 교차는 정확한 원호로 계산).


## 5.2차 패치(v5.2) — O링 계열 확장 (`S` · `AN/AS568` · 사용자 지정)

`o_ring.tsv` 의 기존 P(25)·G(11) 행은 한 글자도 바꾸지 않았고, 아래 두 계열을 이어 붙였습니다.
`series` 열 값은 기존처럼 `P`/`G`, 새 행은 `S`/`AN`, 사용자 지정은 표에 넣지 않고 실행 시 계산합니다(`series = CUSTOM`).

### S 계열 — 18행 (S-3 ~ S-100 대표)

- **출처**: KS B 2805 / JIS B 2401 **S 계열**(축용·가는 선경) 공개 규격표를 2026-12-26 대조했습니다.
  - Rhondama Seals "JIS B 2401 SIZE CHART S" (<https://www.rhondamaseals.co.uk/jis-b-2401-size-chart-s>)
  - O-Ring Handbook JIS B 2401 size chart (<https://oringhandbook.com/jis-b2401-o-ring-size-chart/>)
  - Savvy Rubber JIS B 2401 chart (<https://savvyrubber.com/jis-b-2401-o-ring-size-chart/>)
  - NH O-RING JIS B2401 표 (<https://nh-oring.de/en/o-ring-table-jis-2401/>), 栄和化学工業 JISサイズ一覧 (<https://www.erm.jp/size-s.htm>)
  - aegisseal JIS B 2401 PDF (<http://www.aegisseal.co.kr/pdf/AllO-Rings/JIS_B2401.pdf>), Tobar series-s PDF
- 실은 호칭: S-3, 4, 5, 6, 8, 10, 12, 15, 20(CS 1.5 mm) · S-25, 30, 40, 50, 60, 70, 80, 90, 100(CS 2.0 mm)의 대표 18종.
  d1·cs는 위 표들이 모두 일치하는 값만 실었습니다(예: S-3 → d1 2.5 / CS 1.5, S-20 → 19.5 / 1.5, S-25 → 24.5 / 2.0, S-100 → 99.5 / 2.0).
- **S 계열 d1·cs 대조 메모(솔직)**: 공개 표마다 몇 개 호칭이 조금씩 다릅니다 — S-11.2→S-12 부근 ID(10.5 vs 10.7), S-12.5(12.0 vs 12.5), S-22.4(21.9), S-31.5(31.0) 등.
  그런 호칭은 싣지 않고 5개 표가 일치하는 대표 호칭만 골랐습니다. 전체 66종이 아니라 대표 18종입니다.

### AN 계열(SAE AS568A) — 48행 (AS568-006 ~ AS568-425 대표)

- **출처**: SAE AS568A(인치 대시 번호) O링 사이즈표 2026-12-26 대조, 인치값 × 25.4 mm 를 소수 둘째 자리로 반올림했습니다.
  - Boyd AS568 O-Ring Size Chart PDF (<https://info.boydcorp.com/hubfs/Engineered-Materials/Gaskets-O-Rings/Boyd-AS568O-Ring-Size-Chart.pdf>)
  - Exactseal O-Ring Sizing Chart (<https://www.exactseal.com/o-ring-sizing-chart/>)
  - Simrit / All Seals AS568 Reference PDF (<https://www.allsealsinc.com/simrit-pdfs/AS568.pdf>)
  - Noramark AS568 size chart (<https://www.noramark.com/resources/charts/o-ring-sizes-and-gland-dimensions/>)
  - The O-Ring Store Master Size Chart (<https://www.theoringstore.com/store/index.php?main_page=page_2>)
  - 사용자 본인 저장소 `mr-leeeee/oring` 의 `o_ring_selector.html` `AN_SERIES` 표와도 교차 확인(같은 값).
- 실은 호칭(대표 48종): -006 ~ -030 중 16종(CS 1.78) · -110 ~ -150 중 17종(CS 2.62) · -210 ~ -228 10종(CS 3.53) ·
  -325/-330/-340/-350 4종(CS 5.33) · -425 1종(CS 6.99). 예: -006 2.90/1.78 · -110 9.19/2.62 · -210 18.64/3.53 · -228 56.74/3.53 · -425 113.67/6.99.
- **호칭 규칙**: 표에서는 `AS568-006` 형식으로 부르고, 조회는 `AS568006` · `AS568A-006` · `AN-006` · `AN006` · `-006` · `006` 별칭을 모두 받습니다.
- **주의**: AS568은 5개 단면 계열(-0xx 1.78 · -1xx 2.62 · -2xx 3.53 · -3xx 5.33 · -4xx 6.99 mm)이 있고 전 호칭은 380여 개입니다. 전체가 아니라 국내·항공 유통에서 자주 쓰는 대표 48종만 실었습니다.

### S · AN 행의 홈 치수 (d · bore · groove_w · t_plane) — 솔직 메모

- 표준 홈표(KS B 2799 / JIS B 2401 홈 · Parker AS568 글랜드 표)를 그대로 싣지 않았습니다. **d1·cs만 규격표 값**이고,
  홈 치수는 사용자 `mr-leeeee/oring` 선정식(정적 `벽 여유 0.05 mm/쪽`, `압축률 25 %`)으로 계산한 값입니다:
  `groove_w = CS + 0.1`, `t_plane = 0.75·CS`, `d = d1`(홈 바닥), `bore = d1 + 2·t_plane`(압축 후 외경).
- 예: S-3 → 홈 폭 1.6 · 깊이 1.125 · bore 4.75 mm · AS568-210 → 홈 폭 3.63 · 깊이 2.647 · bore 23.934 mm.
- 동적(운동) 사용 조건을 고르면 팔레트 요약의 자체 선정식 값이 `CS + 2·0.10`(벽 여유 0.10/쪽)으로 바뀌어 비교됩니다.
  양산 전에는 사용 O링 제조사(Parker·NOK 등)의 글랜드 표로 압축률·충전율을 다시 확인하세요.

### 사용자 지정 (`사용자 지정` · d1 · CS · 압축률)

- 입력: `d1`(내경, mm > 0), `CS`(단면, mm > 0), `압축률 compression`(0.05 ~ 0.45, 기본 0.25 = 25 %), 사용 조건(정적/동적).
  범위를 벗어나면 한국어 오류로 거절합니다. 압축률이 권장 20~30 % 밖이면 **주의(Warn)** 표시(도면은 그대로 그립니다).
- 계산식(`mr-leeeee/oring` `o_ring_selector.py` · `o_ring_selector.html` 기준):
  - 홈 폭 `w = CS + 2·벽 여유` (정적 0.05, 동적 0.10 mm/쪽)
  - 홈 깊이 `h = CS·(1 − 압축률)`
  - 기준 지름: 축(홈 바닥) `d = d1`, 구멍(압축 후 외경) `D = d1 + 2·h`
  - ISO 3601-2 권장 지름 틈새 `g` (d1 ≤ 100 → 0.10, ≤ 200 → 0.15, 그 외 0.20 mm) → 권장 구멍 `D + g`
  - 압축률(Squeeze) = 입력 압축률 × 100 %.
- 표시 위치: 팔레트 요약(치수·홈 폭×깊이·축/구멍 기준·압축률), 도면(치수선을 켜면 단면에 `압축 n %`, 정면에 `d=` 추가, 표제에 요약 줄),
  BOM 속성(`PART_NAME = O링 사용자 지정 (정적)`, `SPEC = 사용자 지정 Ød1×CS · 홈 w×h · 축 Ød / 구멍 ØD · 압축 n %`, `KS_STD = 사용자 지정 O링 (KS B 2805 / KS B 2799 식)`).
- 질량: 표 행과 같은 토러스 근사 `π²·(d1+CS)·CS²/4 × 1.25e-6 kg`(NBR 1.25 g/cm³).

### 팔레트 계열 선택 (`P | G | S | AN | 사용자 지정`)

- O링을 고르면 계열 버튼 5개가 나오고, `P`·`G`·`S`·`AN` 은 호칭 드롭다운을 그 계열로 필터합니다(계열 대표 기본 호칭: P-22A · G-25 · S-3 · AS568-006).
- `사용자 지정` 을 고르면 호칭 대신 d1 · CS · 압축률(%) 입력칸이 나옵니다. O링 버튼으로 팔레트를 열면 언제나 `P` · `P-22A` 로 시작합니다.
- 보기 이름: `O링 계열` / `O型圈系列` / `O-ring series`, `사용자 지정` / `自定义` / `Custom`.

## 5.4차 패치(v5.4) — O링 전 호칭 확장 (618행) · 규격표 보기

`o_ring.tsv` 의 기존 P 25행·G 11행(36행)은 값·순서를 그대로 두고, 나머지 호칭을 공개 규격표로 대조해 채웠습니다.
총 **618행 = P 137 · G 56 · S 76 · AN 349**. 표에서 확인되지 않는 호칭은 임의 보간·추정 없이 건너뛰었습니다.

### 계열별 범위와 행 수

| 계열 | 범위 | 행 수 | 구성 |
|---|---|---|---|
| P | P-3 ~ P-400 | 137 | JIS B 2401 정의 122 + 공개 카탈로그 확인 확장 15 (P-13·17·19·33·305·310·325·330·345·350·365·370·380·390·395) |
| G | G-25 ~ G-300 | 56 | G-25~G-300 5 mm 단계 |
| S | S-3 ~ S-200 | 76 | JIS B 2401 정의 66 (S-3~S-150) + 제조사 공개 확장 10 (S-155~S-200, 5 mm 단계) |
| AN | AS568-001~050 (50) · 102~178 (77) · 201~284 (84) · 309~395 (87) · 425~475 (51) | 349 | SAE AS568A 대시 번호 |

### 대조한 공개 표 (2026-12-26)

**JIS B 2401 / KS B 2805 P·G·S** — 서로 다른 여러 공개 표에서 두 곳 이상 일치하는 값만 실었습니다.

- O-Ring Handbook JIS B 2401 size chart — <https://oringhandbook.com/jis-b2401-o-ring-size-chart/>
- NH O-RING JIS B2401 table — <https://nh-oring.de/en/o-ring-table-jis-2401/>
- GE MAO (GMORS) O-Ring Standard Size (JIS B 2401) PDF — <https://www.gmors.com/files/CatalogDownload/file/Ya/gmors-o-ring-jisb-2401.pdf>
- 森清化工 (Morisei) JIS size lists P / S — <https://www.morisei-kako.co.jp/product_info/size/sizelist_p.html> (JIS 호칭에 `*` 를 붙인 제조사 확장 사이즈 구분에 사용)
- 富士ゴム化成 (Fujigomu) S size list — <https://www.fujigom.co.jp/oring/s/>
- Rhondama Seals JIS B 2401 P / G / S charts — <https://www.rhondamaseals.co.uk/jis-b-2401-size-chart-p>
- Savvy Rubber JIS B 2401 chart — <https://savvyrubber.com/jis-b-2401-o-ring-size-chart/>
- 栄和化学工業 (EIWA Rubber) P / G / S pages — <https://www.erm.jp/size-p.htm>
- aegisseal JIS B 2401 PDF (국내 유통사, S-155~S-200 확장 확인) — <http://aegisseal.kr/pdf/AllO-Rings/JIS_B2401.pdf>

**SAE AS568A (AN)** — 인치값을 기준으로 ×25.4 mm 반올림(소수 둘째 자리)했고, 네 곳을 대조했습니다.

- O-Ring Handbook AS568 chart — <https://oringhandbook.com/as568-o-ring-size-chart/>
- Exactseal O-Ring Sizing Chart — <https://www.exactseal.com/o-ring-sizing-chart/>
- Boyd AS568 O-Ring Size Chart PDF — <https://info.boydcorp.com/hubfs/Engineered-Materials/Gaskets-O-Rings/Boyd-AS568O-Ring-Size-Chart.pdf>
- AllSeals Simrit AS568 PDF — <https://www.allsealsinc.com/simrit-pdfs/AS568.pdf>

### 솔직 메모 (차이·건너뛴 호칭)

- **P 계열**: JIS B 2401 정의 122호칭(EIWA·Savvy 목록과 森清 무표시 호칭 일치)에, 둘 이상의 공개 표가 일치하는 확장 15호칭을 더해 137행입니다.
  森清 전용 `*` 확장 호칭 P-23·27·37·43·47 은 다른 공개 표에서 확인되지 않아 싣지 않았고, P-68 은 GMORS PDF 한 곳에만 나타나 건너뛰었습니다. P-2 는 범위 밖(P-3 부터)입니다.
- **G 계열**: G-25~G-300 5 mm 단계 56호칭. EIWA·Savvy 는 G-25~G-200 5 mm + G-210~G-300 10 mm 의 46호칭만 싣고,
  O-Ring Handbook·NH·GMORS·Rhondama 는 56호칭 전체를 싣습니다. 두 곳 이상 일치하는 56호칭을 실었고, G-58 은 GMORS 한 곳의 오기로 보고 건너뛰었습니다. G-20 은 범위 밖입니다.
- **S 계열**: JIS B 2401 정의 66호칭(S-3~S-150) + 제조사 공개 확장 10호칭(S-155~S-200). 森清·富士ゴム化成 은 S-155~S-200 을 "규격에 정한 값이 없는 독자 치수" 로 `*` 표시해 싣고 있어, JIS 정의 호칭과 구분해 적었습니다. Fujigomu 단독 호칭(S-17·19·21·27 등)은 건너뛰었습니다.
  S-11.2 는 10.7 mm, S-12.5 는 12.0 mm(6개 표 일치, Rhondama 만 10.5/12.5)를 썼습니다.
- **AN 계열**: 단면은 -001 1.02 · -002 1.27 · -003 1.52 · -004~-050 1.78 · 1xx 2.62 · 2xx 3.53 · 3xx 5.33 · 4xx 6.99 mm 입니다(v5.2 대표 행은 -001~-003 을 싣지 않아 1.78 로 단순화되어 있었음 — 실제로는 더 작음).
  -425~-475 만 실었습니다(AS568 일반 크기 349종과 일치; O-Ring Handbook 의 -400~-424 는 다른 AS568 표에 없어 제외).
  -388~-391 은 인치값×25.4 = 481.46·506.86·532.26·557.66 mm(Exactseal 은 481.41 등 0.05 mm 작게 적음 — Boyd·Apple Rubber 계열 변환값과 일치하는 계산값 채택).
  -339 는 81.92 mm(Exactseal 91.92 오기), -456 은 인치 13.475 → 342.27 mm(O-Ring Handbook·Exactseal 인치 열 13.457 오기, mm 열·Boyd 일치), -284·-319 는 Boyd PDF 오기(459.06·26.26)를 제외했습니다.
- **홈 치수(d·bore·groove_w·t_plane)**: 기존 P 25행·G 11행(36행)은 KS B 2799 / JIS B 2401 표준 홈 표값을 그대로 유지했습니다.
  그 밖의 새 행과 S·AN 전 행은 전용 표준 홈표 행이 없어 사용자 `mr-leeeee/oring` 정적 선정식(벽 여유 0.05 mm/쪽, 압축률 25 %)으로 계산했습니다:
  `d = d1`, `t_plane = 0.75·CS`, `bore = d1 + 1.5·CS`, `groove_w = CS + 0.1`.
  팔레트의 `규격표` 창 아래에도 이 구분을 적어 두었습니다.
- 데이터 생성 스크립트: 레포 밖 `/workspace/.work-ks-parts-data/build_ks_v54_oring_data.py` (공개 표 원문은 `/workspace/tmp/ks54_src`).
