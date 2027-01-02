import 'package:flutter_test/flutter_test.dart';
import 'package:velvet/src/rust/api/types.dart';
import 'package:velvet/src/util/repeat_presets.dart';

// Every case of apps/web/src/lib/repeat.test.ts.
// 2026-12-03 is a Thursday, the first of its weekday in December.
const start = '2026-12-03';

RepeatRuleDto rule(
  FreqDto freq, {
  int interval = 1,
  List<WeekdayDto> weekdays = const [],
  MonthlyByDto? monthly,
  RepeatEndDto end = const RepeatEndDto.never(),
}) => RepeatRuleDto(
  freq: freq,
  interval: interval,
  weekdays: weekdays,
  monthly: monthly,
  end: end,
);

void main() {
  group('rule/form mapping', () {
    test('roundtrips a monthly nth-weekday rule ending after 3', () {
      final r = rule(
        FreqDto.monthly,
        monthly: const MonthlyByDto.nthWeekday(n: 1, weekday: WeekdayDto.thu),
        end: const RepeatEndDto.after(3),
      );
      final form = ruleToForm(r, start);
      expect(form.freq, FreqDto.monthly);
      expect(form.monthlyKind, MonthlyKind.nth);
      expect(form.endKind, EndKind.after);
      expect(form.endAfter, 3);
      expect(ruleEquals(formToRule(form, start), r), isTrue);
    });

    test('keeps the 31st when edited in a shorter month', () {
      int dayOf(RepeatForm form, String ymd) =>
          (formToRule(form, ymd).monthly! as MonthlyByDto_DayOfMonth).field0;
      final form = ruleToForm(
        presetRule(Preset.monthly, '2027-01-31'),
        '2027-02-28',
      );
      expect(dayOf(form, '2027-02-28'), 31);
      expect(dayOf(form, '2027-02-27'), 27);
      expect(dayOf(form, '2028-02-28'), 28); // a leap year
      final fresh = defaultForm('2027-02-28').copyWith(freq: FreqDto.monthly);
      expect(dayOf(fresh, '2027-02-28'), 28);
      final mid = ruleToForm(
        presetRule(Preset.monthly, '2027-01-15'),
        '2027-01-31',
      );
      expect(dayOf(mid, '2027-01-31'), 31);
    });

    test('a daily rule opens with no weekdays', () {
      final f = ruleToForm(rule(FreqDto.daily), start);
      expect(f.freq, FreqDto.daily);
      expect(f.weekdays, isEmpty);
    });

    test('roundtrips weekly weekdays and an end date', () {
      final r = rule(
        FreqDto.weekly,
        interval: 2,
        weekdays: [WeekdayDto.mon, WeekdayDto.wed],
        end: const RepeatEndDto.on_('2027-01-31'),
      );
      expect(ruleEquals(formToRule(ruleToForm(r, start), start), r), isTrue);
    });

    test('drops options that do not apply to the frequency', () {
      final f = defaultForm(start).copyWith(
        freq: FreqDto.daily,
        weekdays: [WeekdayDto.mon],
        monthlyKind: MonthlyKind.nth,
      );
      expect(ruleEquals(formToRule(f, start), rule(FreqDto.daily)), isTrue);
    });

    test('defaults to weekly on the start weekday, 3 months, 13 times', () {
      // 2026-12-03 is a Thursday.
      final f = defaultForm(start);
      expect(f.freq, FreqDto.weekly);
      expect(f.weekdays, [WeekdayDto.thu]);
      expect(f.interval, 1);
      expect(f.endKind, EndKind.never);
      expect(f.endOn, '2027-03-03');
      expect(f.endAfter, 13);
      expect(addMonths('2026-11-30', 3), '2027-02-28');
      expect(addMonths('2026-12-04', 3), '2027-03-04');
      expect(addMonths('2026-12-31', 3), '2027-03-31');
      expect(addMonths('2027-01-31', 3), '2027-04-30');
      expect(addMonths('2028-02-29', 12), '2029-02-28');
    });
  });

  group('nthWeekdayOf', () {
    test('counts the occurrence and maps the 5th to last', () {
      var r = nthWeekdayOf('2026-12-03');
      expect((r.n, r.weekday), (1, WeekdayDto.thu));
      r = nthWeekdayOf('2026-12-24');
      expect((r.n, r.weekday), (4, WeekdayDto.thu));
      r = nthWeekdayOf('2026-12-31');
      expect((r.n, r.weekday), (-1, WeekdayDto.thu));
    });
  });

  group('presets and summary', () {
    test('recognises presets', () {
      expect(presetOf(null, start), Preset.none);
      expect(presetOf(presetRule(Preset.weekly, start), start), Preset.weekly);
      expect(presetOf(presetRule(Preset.weekly, start), '2026-12-04'), isNull);
    });

    test('summarises', () {
      expect(repeatSummary(presetRule(Preset.daily, start)), 'Every day');
      expect(
        repeatSummary(
          rule(
            FreqDto.weekly,
            interval: 2,
            weekdays: [WeekdayDto.mon, WeekdayDto.wed],
            end: const RepeatEndDto.after(3),
          ),
        ),
        'Every 2 weeks on Mon, Wed, 3 times',
      );
      expect(
        repeatSummary(
          rule(
            FreqDto.monthly,
            monthly: const MonthlyByDto.nthWeekday(
              n: -1,
              weekday: WeekdayDto.fri,
            ),
          ),
        ),
        'Every month on the last Friday',
      );
    });
  });
}
