import 'package:flutter/material.dart';

import '../../reminders/permissions.dart';
import '../scope.dart';
import 'settings_screen.dart' show SettingsTile;
import '../theme.dart';

/// Settings > Permissions: whether each permission reminders rely on is
/// granted, with a button to grant it. The state is read again when the app
/// comes back from the system screens.
class PermissionsScreen extends StatefulWidget {
  const PermissionsScreen({super.key});

  @override
  State<PermissionsScreen> createState() => _PermissionsScreenState();
}

class _PermissionsScreenState extends State<PermissionsScreen>
    with WidgetsBindingObserver {
  PermissionStates? _states;
  bool _started = false;

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addObserver(this);
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    if (_started) return;
    _started = true;
    _refresh();
  }

  @override
  void dispose() {
    WidgetsBinding.instance.removeObserver(this);
    super.dispose();
  }

  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    if (state == AppLifecycleState.resumed) _refresh();
  }

  Future<void> _refresh() async {
    final p = VelvetScope.of(context).permissions;
    if (p == null) return;
    final s = await p.states();
    if (mounted) setState(() => _states = s);
  }

  Future<void> _grant(Future<void> Function() ask) async {
    await ask();
    if (!mounted) return;
    await _refresh();
  }

  @override
  Widget build(BuildContext context) {
    final p = VelvetScope.of(context).permissions;
    final s = _states;
    Widget row(
      String title,
      String why,
      bool? granted,
      Future<void> Function()? grant,
    ) => SettingsTile(
      title: title,
      subtitle: granted == null
          ? why
          : '${granted ? 'Allowed' : 'Not allowed'}. $why',
      trailing: granted == false && grant != null
          ? FilledButton.tonal(
              onPressed: () => _grant(grant),
              child: const Text('Allow'),
            )
          : null,
    );
    final page = cardColor(Theme.of(context).colorScheme);
    return Scaffold(
      backgroundColor: page,
      appBar: AppBar(backgroundColor: page, title: const Text('Permissions')),
      body: ListView(
        children: [
          row(
            'Notifications',
            'Shows your reminders.',
            s?.notifications,
            p?.grantNotifications,
          ),
          if (androidPermissions) ...[
            row(
              'Alarms & reminders',
              'Lets reminders arrive at the exact time.',
              s?.exactAlarms,
              p?.grantExact,
            ),
            row(
              'Battery',
              'Lets reminders and sync run on schedule.',
              s?.batteryExempt,
              p?.grantBattery,
            ),
          ],
        ],
      ),
    );
  }
}
