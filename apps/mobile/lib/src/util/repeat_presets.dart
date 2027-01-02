// Mapping between the Repeats page's form and the core's RepeatRule, plus the
// texts that describe a rule. A port of apps/web/src/lib/repeat.ts. It builds
// rules; the core (checkRepeat) decides whether a rule is valid.
import '../rust/api/types.dart';

/// The core's weekdays indexed like JS getDay(): 0 = Sunday.
const weekdayCodes = <WeekdayDto>[
  WeekdayDto.sun,
  WeekdayDto.mon,
  WeekdayDto.tue,
  WeekdayDto.wed,
  WeekdayDto.thu,
  WeekdayDto.fri,
  WeekdayDto.sat,
];
const weekdayNames = <String>[
  'Sunday',
  'Monday',
  'Tuesday',
  'Wednesday',
  'Thursday',
  'Friday',
  'Saturday',
];
const _weekdayAbbr = <String>['Sun', 'Mon', 'Tue', 'Wed', 'Thu', 'Fri', 'Sat'];
const monthNames = <String>[
  'January',
  'February',
  'March',
  'April',
  'May',
  'June',
  'July',
  'August',
  'September',
  'October',
  'November',
  'December',
];

enum MonthlyKind { day, nth }

enum EndKind { never, on, after }

class RepeatForm {
  const RepeatForm({
    required this.freq,
    required this.interval,
    required this.weekdays,
    required this.monthlyKind,
    this.monthDay,
    required this.endKind,
    required this.endOn,
    required this.endAfter,
  });

  final FreqDto freq;
  final int interval;
  final List<WeekdayDto> weekdays;
  final MonthlyKind monthlyKind;

  /// The day of the month of the rule being edited, if it has one.
  final int? monthDay;
  final EndKind endKind;
  final String endOn;
  final int endAfter;

  RepeatForm copyWith({
    FreqDto? freq,
    int? interval,
    List<WeekdayDto>? weekdays,
    MonthlyKind? monthlyKind,
    int? monthDay,
    EndKind? endKind,
    String? endOn,
    int? endAfter,
  }) => RepeatForm(
    freq: freq ?? this.freq,
    interval: interval ?? this.interval,
    weekdays: weekdays ?? this.weekdays,
    monthlyKind: monthlyKind ?? this.monthlyKind,
    monthDay: monthDay ?? this.monthDay,
    endKind: endKind ?? this.endKind,
    endOn: endOn ?? this.endOn,
    endAfter: endAfter ?? this.endAfter,
  );
}

({int y, int m, int d}) _parts(String ymd) {
  final p = ymd.split('-').map(int.parse).toList();
  return (y: p[0], m: p[1], d: p[2]);
}

String _fmt(DateTime t) =>
    '${t.year.toString().padLeft(4, '0')}-${t.month.toString().padLeft(2, '0')}-${t.day.toString().padLeft(2, '0')}';

/// 0 = Sunday .. 6 = Saturday.
int weekdayIndexOf(String ymd) {
  final p = _parts(ymd);
  return DateTime.utc(p.y, p.m, p.d).weekday % 7;
}

/// The date [months] months after [ymd] (clamped to the end of that month).
String addMonths(String ymd, int months) {
  final p = _parts(ymd);
  final last = DateTime.utc(p.y, p.m + months + 1, 0).day;
  return _fmt(DateTime.utc(p.y, p.m + months, p.d < last ? p.d : last));
}

/// Which occurrence of its weekday [ymd] is in its month: 1..4, or -1 for the
/// 5th (the last).
({int n, WeekdayDto weekday}) nthWeekdayOf(String ymd) {
  final n = (_parts(ymd).d / 7).ceil();
  return (n: n > 4 ? -1 : n, weekday: weekdayCodes[weekdayIndexOf(ymd)]);
}

/// The day that a monthly repeat from [ymd] is on. A rule for the 31st keeps it
/// in a shorter month, where it is on the last day.
int monthDayOf(RepeatForm f, String ymd) {
  final p = _parts(ymd);
  final old = f.monthDay ?? 0;
  final isLast = p.d == DateTime.utc(p.y, p.m + 1, 0).day;
  return isLast && old > p.d ? old : p.d;
}

String _ordinal(int n) =>
    n == -1 ? 'last' : const ['', '1st', '2nd', '3rd', '4th'][n];

String dayName(WeekdayDto code) => weekdayNames[weekdayCodes.indexOf(code)];

String nthLabel(String ymd) {
  final r = nthWeekdayOf(ymd);
  return 'the ${_ordinal(r.n)} ${dayName(r.weekday)}';
}

/// A new rule, as Google's Repeats page opens: weekly on the start day, ending
/// (if chosen) three months on or after 13 occurrences.
RepeatForm defaultForm(String startsYmd) => RepeatForm(
  freq: FreqDto.weekly,
  interval: 1,
  weekdays: [weekdayCodes[weekdayIndexOf(startsYmd)]],
  monthlyKind: MonthlyKind.day,
  endKind: EndKind.never,
  endOn: addMonths(startsYmd, 3),
  endAfter: 13,
);

RepeatForm ruleToForm(RepeatRuleDto rule, String startsYmd) {
  final base = defaultForm(startsYmd);
  final end = rule.end;
  return base.copyWith(
    freq: rule.freq,
    interval: rule.interval,
    weekdays: [...rule.weekdays],
    monthlyKind: rule.monthly is MonthlyByDto_NthWeekday
        ? MonthlyKind.nth
        : MonthlyKind.day,
    monthDay: switch (rule.monthly) {
      MonthlyByDto_DayOfMonth(:final field0) => field0,
      _ => null,
    },
    endKind: switch (end) {
      RepeatEndDto_Never() => EndKind.never,
      RepeatEndDto_On() => EndKind.on,
      RepeatEndDto_After() => EndKind.after,
    },
    endOn: end is RepeatEndDto_On ? end.field0 : base.endOn,
    endAfter: end is RepeatEndDto_After ? end.field0 : base.endAfter,
  );
}

RepeatRuleDto formToRule(RepeatForm f, String startsYmd) {
  MonthlyByDto? monthly;
  if (f.freq == FreqDto.monthly) {
    if (f.monthlyKind == MonthlyKind.day) {
      monthly = MonthlyByDto.dayOfMonth(monthDayOf(f, startsYmd));
    } else {
      final r = nthWeekdayOf(startsYmd);
      monthly = MonthlyByDto.nthWeekday(n: r.n, weekday: r.weekday);
    }
  }
  return RepeatRuleDto(
    freq: f.freq,
    interval: f.interval,
    weekdays: f.freq == FreqDto.weekly ? [...f.weekdays] : [],
    monthly: monthly,
    end: switch (f.endKind) {
      EndKind.never => const RepeatEndDto.never(),
      EndKind.on => RepeatEndDto.on_(f.endOn),
      EndKind.after => RepeatEndDto.after(f.endAfter),
    },
  );
}

enum Preset { none, daily, weekly, monthly, yearly }

RepeatRuleDto _rule(
  FreqDto freq, [
  List<WeekdayDto> weekdays = const [],
  MonthlyByDto? monthly,
]) => RepeatRuleDto(
  freq: freq,
  interval: 1,
  weekdays: weekdays,
  monthly: monthly,
  end: const RepeatEndDto.never(),
);

/// The preset rules for a start date. [Preset.none] has no rule.
RepeatRuleDto presetRule(Preset p, String startsYmd) {
  switch (p) {
    case Preset.none:
      throw ArgumentError('none has no rule');
    case Preset.daily:
      return _rule(FreqDto.daily);
    case Preset.weekly:
      return _rule(FreqDto.weekly, [weekdayCodes[weekdayIndexOf(startsYmd)]]);
    case Preset.monthly:
      return _rule(
        FreqDto.monthly,
        const [],
        MonthlyByDto.dayOfMonth(_parts(startsYmd).d),
      );
    case Preset.yearly:
      return _rule(FreqDto.yearly);
  }
}

String presetLabel(Preset p, String startsYmd) {
  final c = _parts(startsYmd);
  switch (p) {
    case Preset.none:
      return 'Does not repeat';
    case Preset.daily:
      return 'Daily';
    case Preset.weekly:
      return 'Weekly on ${dayName(weekdayCodes[weekdayIndexOf(startsYmd)])}';
    case Preset.monthly:
      return 'Monthly on day ${c.d}';
    case Preset.yearly:
      return 'Annually on ${monthNames[c.m - 1]} ${c.d}';
  }
}

/// Structural equality for rules (the generated DTO compares lists by
/// identity).
bool ruleEquals(RepeatRuleDto? a, RepeatRuleDto? b) {
  if (a == null || b == null) return a == b;
  if (a.freq != b.freq || a.interval != b.interval) return false;
  if (a.weekdays.length != b.weekdays.length) return false;
  for (var i = 0; i < a.weekdays.length; i++) {
    if (a.weekdays[i] != b.weekdays[i]) return false;
  }
  return a.monthly == b.monthly && a.end == b.end;
}

/// The preset a rule equals for this start date, or null for a custom rule.
Preset? presetOf(RepeatRuleDto? rule, String startsYmd) {
  if (rule == null) return Preset.none;
  for (final p in [
    Preset.daily,
    Preset.weekly,
    Preset.monthly,
    Preset.yearly,
  ]) {
    if (ruleEquals(presetRule(p, startsYmd), rule)) return p;
  }
  return null;
}

/// A short description of a rule, e.g. "Every 2 weeks on Mon, Wed, 3 times".
String repeatSummary(RepeatRuleDto rule) {
  final unit = switch (rule.freq) {
    FreqDto.daily => 'day',
    FreqDto.weekly => 'week',
    FreqDto.monthly => 'month',
    FreqDto.yearly => 'year',
  };
  var s = rule.interval == 1
      ? 'Every $unit'
      : 'Every ${rule.interval} ${unit}s';
  if (rule.freq == FreqDto.weekly && rule.weekdays.isNotEmpty) {
    s +=
        ' on ${rule.weekdays.map((w) => _weekdayAbbr[weekdayCodes.indexOf(w)]).join(', ')}';
  }
  final m = rule.monthly;
  if (m != null) {
    switch (m) {
      case MonthlyByDto_DayOfMonth(:final field0):
        s += ' on day $field0';
      case MonthlyByDto_NthWeekday(:final n, :final weekday):
        s +=
            ' on ${n == -1 ? 'the last' : 'the ${_ordinal(n)}'} ${dayName(weekday)}';
    }
  }
  switch (rule.end) {
    case RepeatEndDto_Never():
      break;
    case RepeatEndDto_On(:final field0):
      s += ', until $field0';
    case RepeatEndDto_After(:final field0):
      s += ', $field0 times';
  }
  return s;
}
