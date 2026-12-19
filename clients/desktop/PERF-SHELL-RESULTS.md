# Desktop shell stage results

## Stage clocks on PERF-BASELINE fixtures (ms from process spawn)

| Size | Route | Samples | Setup | Skeleton | Boot | Screen | Skeleton→boot | Boot→screen |
|---:|---|---:|---:|---:|---:|---:|---:|---:|
| 1000 | tasks | 3 | 239 | 548 | 637 | 799 | 89 | 155 |
| 1000 | activity | 3 | 230 | 510 | 606 | 750 | 96 | 145 |
| 1000 | chat | 3 | 235 | 497 | 592 | 754 | 99 | 166 |
| 1000 | approvals | 3 | 229 | 519 | 614 | 771 | 88 | 157 |
| 2000 | tasks | 3 | 232 | 520 | 628 | 809 | 107 | 181 |
| 2000 | activity | 3 | 227 | 492 | 591 | 768 | 96 | 178 |
| 2000 | chat | 3 | 227 | 537 | 629 | 809 | 95 | 185 |
| 2000 | approvals | 3 | 227 | 526 | 623 | 821 | 97 | 205 |
| 4000 | tasks | 3 | 225 | 486 | 586 | 764 | 104 | 178 |
| 4000 | activity | 3 | 225 | 482 | 592 | 772 | 109 | 183 |
| 4000 | chat | 3 | 235 | 533 | 626 | 818 | 93 | 192 |
| 4000 | approvals | 3 | 228 | 495 | 610 | 872 | 112 | 262 |

## Onboarding cold and warm opens

| Open | Skeleton | Boot | Screen | Catalog source | Catalog spawn ms |
|---|---:|---:|---:|---|---:|
| cold | 484 | 521 | 608 | spawn | 3.5 |
| warm median | 481 | 529 | 615 | disk | 0 |
