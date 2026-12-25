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

### o_ring.tsv — O링 & 홈 36행 (P 25 + G 11)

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
