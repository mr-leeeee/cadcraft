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
