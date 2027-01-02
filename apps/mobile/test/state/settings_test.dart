import 'package:flutter_test/flutter_test.dart';
import 'package:velvet/src/rust/api/types.dart';
import 'package:velvet/src/state/secret_store.dart';
import 'package:velvet/src/state/settings.dart';
import 'package:velvet/src/util/repeat_presets.dart';
import 'package:shared_preferences/shared_preferences.dart';

import '../support/fakes.dart';

Future<AppSettings> load([Map<String, Object> initial = const {}]) async {
  SharedPreferences.setMockInitialValues(initial);
  return AppSettings.load();
}

void main() {
  test('defaults', () async {
    final s = await load();
    expect(s.mode, DeviceMode.welcome);
    expect(s.reminderMinutes, 540);
    expect(s.theme, ThemeChoice.system);
    expect(s.wallpaperColors, isFalse);
    expect(s.lastClientId, isNull);
    expect(s.shownReminders, isEmpty);
    expect(s.askedExactAlarm, isFalse);
    expect(s.askedNotifications, isFalse);
    expect(s.serverUrl, isNull);
    expect(s.lastMoveCheck, isNull);
    expect(s.movedNotice, isNull);
  });

  test('server setting round-trips through a reload', () async {
    final s = await load();
    s.serverUrl = 'https://tasks.example.com/sync';
    s.lastMoveCheck = 1234;
    s.movedNotice = 'new.example.com';
    await Future<void>.delayed(Duration.zero);
    final again = await AppSettings.load();
    expect(again.serverUrl, 'https://tasks.example.com/sync');
    expect(again.lastMoveCheck, 1234);
    expect(again.movedNotice, 'new.example.com');
    again.lastMoveCheck = null;
    again.movedNotice = null;
    expect(again.lastMoveCheck, isNull);
    expect(again.movedNotice, isNull);
  });

  test('values round-trip through a reload', () async {
    final s = await load();
    s.mode = DeviceMode.local;
    s.theme = ThemeChoice.dark;
    s.wallpaperColors = true;
    s.lastClientId = 'abc';
    s.askedExactAlarm = true;
    s.askedNotifications = true;
    s.reminderMinutes = 8 * 60 + 30;
    await Future<void>.delayed(Duration.zero);
    final again = await AppSettings.load();
    expect(again.mode, DeviceMode.local);
    expect(again.theme, ThemeChoice.dark);
    expect(again.wallpaperColors, isTrue);
    expect(again.lastClientId, 'abc');
    expect(again.askedExactAlarm && again.askedNotifications, isTrue);
    expect(again.reminderMinutes, 510);
  });

  test('reminderMinutes off is stored as -1 and reads back as null', () async {
    final s = await load();
    s.reminderMinutes = null;
    await Future<void>.delayed(Duration.zero);
    final prefs = await SharedPreferences.getInstance();
    expect(prefs.getInt('reminderMinutes'), -1);
    expect((await AppSettings.load()).reminderMinutes, isNull);
  });

  test('the add sheet draft round-trips', () async {
    final s = await load();
    expect(s.addDraft, isNull);
    const rules = <RepeatRuleDto?>[
      null,
      RepeatRuleDto(
        freq: FreqDto.weekly,
        interval: 2,
        weekdays: [WeekdayDto.mon, WeekdayDto.fri],
        end: RepeatEndDto.never(),
      ),
      RepeatRuleDto(
        freq: FreqDto.monthly,
        interval: 1,
        weekdays: [],
        monthly: MonthlyByDto.dayOfMonth(31),
        end: RepeatEndDto.on_('2027-01-31'),
      ),
      RepeatRuleDto(
        freq: FreqDto.monthly,
        interval: 1,
        weekdays: [],
        monthly: MonthlyByDto.nthWeekday(n: -1, weekday: WeekdayDto.sun),
        end: RepeatEndDto.after(13),
      ),
    ];
    const whens = [WhenDto.allDay('2026-12-04'), WhenDto.at(1796378400000)];
    for (final rule in rules) {
      for (final when in whens) {
        s.addDraft = NewTaskDto(
          list: const ListKeyDto.named('Errands'),
          parent: 'p',
          title: 'Call "mum"',
          details: 'a\nb',
          when: when,
          starred: true,
          priority: 'H',
          repeat: rule,
          nag: 15,
          tags: const [],
        );
        final d = (await AppSettings.load()).addDraft!;
        expect((d.title, d.details, d.parent), ('Call "mum"', 'a\nb', 'p'));
        expect(d.list, const ListKeyDto.named('Errands'));
        expect((d.when, d.starred, d.priority, d.nag), (when, true, 'H', 15));
        expect(ruleEquals(d.repeat, rule), isTrue);
      }
    }
    s.addDraft = null;
    expect((await AppSettings.load()).addDraft, isNull);
  });

  test('shownReminders round-trips as JSON', () async {
    final s = await load();
    await s.saveShown({'t1@5': 1000, 't2@9': 2000});
    final prefs = await SharedPreferences.getInstance();
    expect(prefs.getString('shownReminders'), isA<String>());
    expect((await AppSettings.load()).shownReminders, {
      't1@5': 1000,
      't2@9': 2000,
    });
  });

  test('notifies listeners on change', () async {
    final s = await load();
    var n = 0;
    s.addListener(() => n++);
    s.theme = ThemeChoice.light;
    expect(n, 1);
  });

  group('device mode', () {
    const record = AccountRecord(
      email: 'a@example.test',
      clientId: 'uuid-1',
      keyFormat: 2,
    );

    test('an account is synced', () async {
      final s = await load({'mode': 'local'});
      s.account = record;
      expect(s.mode, DeviceMode.synced);
    });

    test('otherwise local is local', () async {
      expect((await load({'mode': 'local'})).mode, DeviceMode.local);
    });

    test('otherwise welcome', () async {
      expect((await load()).mode, DeviceMode.welcome);
    });

    test('the account record round-trips as JSON', () async {
      final s = await load();
      expect(s.account, isNull);
      s.account = record;
      await Future<void>.delayed(Duration.zero);
      final prefs = await SharedPreferences.getInstance();
      expect(prefs.getString('account'), isA<String>());
      expect(
        prefs.getString('account'),
        '{"email":"a@example.test","clientId":"uuid-1","keyFormat":2}',
      );
      expect((await AppSettings.load()).account, record);
      s.account = null;
      expect(s.account, isNull);
      expect((await AppSettings.load()).account, isNull);
    });

    test('an unreadable account record reads as none', () async {
      expect((await load({'account': 'not json'})).account, isNull);
    });

    test('a stored account with keyFormat 1 reads as none', () async {
      const one =
          '{"email":"a@example.test","clientId":"uuid-1","keyFormat":1}';
      expect((await load({'account': one})).account, isNull);
    });
  });

  group('secret store', () {
    test("clearAll removes the device's secrets", () async {
      final backend = MemorySecretBackend({
        'session': 's',
        'encryptionKey': 'k',
        'pendingKey': '{}',
        'unrelated': 'x',
      });
      await SecretStore(backend).clearAll();
      expect(backend.values, {'unrelated': 'x'});
    });
  });
}
