# Historical Phase14 actual Windows GUI attempt — partial, not a pass

[Run 53238879939](https://github.com/linzhelan/omp-studio-rust/actions/runs/53238879939), job 164869264409, source `bdcdfe765275a5279ed73c22ff03f1f373eaa57b`. Exact published Phase14 asset independently proven; full Windows test compile and 4 safety/selection gate tests passed. Actual native direct download completed and showed exact SHA-256/size receipt **before installation**. Test verified no managed v2 runtime directory existed then. A separate real native install click produced verified managed runtime. Form opened, but subsequent native Review click did not reach `config_review`. No vault/bootstrap/credential or restricted session proof from this attempt; all production gates false.

Actual screenshot demonstrates narrow provider/model/URL fields and Review footer partly under Windows taskbar. Product fix `5c2b8ed935bc564287666bbb5542d62778d5fc06` explicitly sizes full-width fields/scroll content, uses a compact default window and nonshrinking pinned Review/Cancel controls. Test additionally waits previous HWND closure and refuses out-of-working-area native clicks. A complete new actual run is required.

![Actual verified download, before install](screenshots/strict-v2-first-03-download-verified-not-installed.png)

![Actual separate verified install](screenshots/strict-v2-first-04-install-verified.png)

![Actual failed form layout on the earlier attempt](screenshots/strict-v2-first-failure.png)
