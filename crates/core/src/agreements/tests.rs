use super::*;
use crate::model::{AppId, AppSummary};

#[test]
fn each_piece_winetricks_puts_in_is_named_with_its_licence() {
    let vc = of_winetricks("vcrun2022");
    assert_eq!(vc.key, "winetricks:vcrun2022");
    assert!(vc.name.starts_with("Microsoft Visual C++") && vc.url.contains("vs2022-cruntime"));
    assert!(of_winetricks("vcrun2010").url.contains("latest-supported-vc-redist"));
    assert!(of_winetricks("webview2").url.contains("eula/webview2"));
    assert_eq!(of_winetricks("arial").url, of_winetricks("corefonts").url);
    assert!(of_winetricks("d3dcompiler_43").name.contains("DirectX"));
    // One with no licence page of its own says where to find out.
    let rich = of_winetricks("riched20");
    assert!(rich.url.contains("Winetricks") && rich.name.contains("riched20"));
    for piece in ["vcrun2022", "webview2", "corefonts", "d3dcompiler_43", "dotnet48", "msls31"] {
        assert!(of_winetricks(piece).url.starts_with("https://"), "{piece}");
    }
}

#[test]
fn an_apps_own_agreements_come_first_else_its_licence_where_it_is_published() {
    let mut app = AppSummary::new(AppId::parse("winget:Example.Tool").unwrap(), "Tool");
    app.homepage = "https://tool.example/".into();
    let own = of_app(&app, How::Winget);
    assert_eq!(own.len(), 1);
    assert_eq!((own[0].key.as_str(), own[0].url.as_str()), ("app:winget:Example.Tool", "https://tool.example/"));
    assert!(own[0].name.contains("winget accepts for you"));
    app.agreements = vec![Agreement {
        key: "app:winget:Example.Tool:EULA".into(),
        name: "EULA".into(),
        url: "https://tool.example/eula".into(),
    }];
    assert_eq!(of_app(&app, How::QuietInstaller), app.agreements);
    // What was accepted is not asked again.
    let accepted = [Accepted { agreement: app.agreements[0].clone(), on: "2026-12-02".into() }];
    assert!(not_yet(&app.agreements, &accepted).is_empty());
    assert_eq!(not_yet(&own, &accepted).len(), 1);
}
