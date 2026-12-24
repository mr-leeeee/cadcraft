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
