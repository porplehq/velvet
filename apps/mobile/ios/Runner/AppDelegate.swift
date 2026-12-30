import Flutter
import UIKit
import workmanager_apple

@main
@objc class AppDelegate: FlutterAppDelegate, FlutterImplicitEngineDelegate {
  override func application(
    _ application: UIApplication,
    didFinishLaunchingWithOptions launchOptions: [UIApplication.LaunchOptionsKey: Any]?
  ) -> Bool {
    // Reminders, also while the app is open.
    UNUserNotificationCenter.current().delegate = self as UNUserNotificationCenterDelegate
    // The background run (lib/src/background/background.dart): its engine needs
    // the plugins, and iOS wants the task before the launch ends. The name is
    // also in Info.plist.
    WorkmanagerPlugin.setPluginRegistrantCallback { registry in
      GeneratedPluginRegistrant.register(with: registry)
    }
    WorkmanagerPlugin.registerPeriodicTask(
      withIdentifier: "velvet.sync", earliestBeginInSeconds: NSNumber(value: 15 * 60))
    return super.application(application, didFinishLaunchingWithOptions: launchOptions)
  }

  func didInitializeImplicitFlutterEngine(_ engineBridge: FlutterImplicitEngineBridge) {
    GeneratedPluginRegistrant.register(with: engineBridge.pluginRegistry)
    // The parts of MainActivity.kt's channels that iOS has.
    let messenger = engineBridge.applicationRegistrar.messenger()
    FlutterMethodChannel(name: "app.velvettasks/platform", binaryMessenger: messenger)
      .setMethodCallHandler { call, result in
        let info = Bundle.main.infoDictionary
        guard call.method == "version",
          let name = info?["CFBundleShortVersionString"] as? String,
          let code = Int(info?["CFBundleVersion"] as? String ?? "")
        else { return result(FlutterMethodNotImplemented) }
        result(["name": name, "code": code])
      }
    FlutterMethodChannel(name: "app.velvettasks/tz", binaryMessenger: messenger)
      .setMethodCallHandler { call, result in
        guard call.method == "getDeviceModel" else { return result(FlutterMethodNotImplemented) }
        result(UIDevice.current.model)
      }
  }
}
