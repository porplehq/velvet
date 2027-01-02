import 'dart:math' show max;

import 'package:flutter/material.dart';
import 'package:timezone/timezone.dart' as tz;

import '../../core/engine.dart';
import '../../rust/api/types.dart';
import '../../util/date_labels.dart';
import '../../util/repeat_presets.dart';
import '../../util/when_parts.dart';
import '../error_text.dart';
import '../scope.dart';
import '../theme.dart';
import 'date_fields.dart';

/// What the Repeats page hands back: the rule, and the (possibly changed)
/// date and time of the task.
class RepeatResult {
  const RepeatResult(this.rule, this.when);
  final RepeatRuleDto rule;
  final WhenDto when;
}

/// The full-screen "Repeats" page. Done asks the core (`checkRepeat`) first
/// and stays open showing its message when the core refuses. Back returns
/// null and leaves whatever opened it (the date dialog) as it was.
Future<RepeatResult?> showRepeatDialog(
  BuildContext context, {
  RepeatRuleDto? rule,
  WhenDto? when,
  String? deadline,
}) {
  return Navigator.of(context).push<RepeatResult>(
    MaterialPageRoute(
      fullscreenDialog: true,
      builder: (_) => _RepeatPage(rule: rule, when: when, deadline: deadline),
    ),
  );
}

class _RepeatPage extends StatefulWidget {
  const _RepeatPage({this.rule, this.when, this.deadline});

  final RepeatRuleDto? rule;
  final WhenDto? when;
  final String? deadline;

  @override
  State<_RepeatPage> createState() => _RepeatPageState();
}

class _RepeatPageState extends State<_RepeatPage> {
  late WhenParts _start;
  late RepeatForm _form;
  late final TextEditingController _interval;
  late final TextEditingController _after;
  String? _error;
  bool _busy = false;
  bool _init = false;
  // Whether the end date came from the rule or was picked here (so it no
  // longer follows the start date).
  bool _endOnTouched = false;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    if (_init) return;
    _init = true;
    final scope = VelvetScope.of(context);
    _start = whenToParts(widget.when, scope.clock.now(), tz.local);
    final r = widget.rule;
    _form = r == null ? defaultForm(_start.ymd) : ruleToForm(r, _start.ymd);
    _endOnTouched = r != null && r.end is RepeatEndDto_On;
    _interval = TextEditingController(text: '${_form.interval}');
    _after = TextEditingController(text: '${_form.endAfter}');
  }

  @override
  void dispose() {
    _interval.dispose();
    _after.dispose();
    super.dispose();
  }

  void _set(RepeatForm f) => setState(() {
    _form = f;
    _error = null;
  });

  int? _int(TextEditingController c) {
    final n = int.tryParse(c.text.trim());
    return n != null && n >= 1 ? n : null;
  }

  bool get _valid =>
      _int(_interval) != null &&
      (_form.endKind != EndKind.after || _int(_after) != null);

  void _changeFreq(FreqDto freq) => _set(
    _form.copyWith(
      freq: freq,
      weekdays: freq == FreqDto.weekly && _form.weekdays.isEmpty
          ? [weekdayCodes[weekdayIndexOf(_start.ymd)]]
          : _form.weekdays,
    ),
  );

  Future<void> _done() async {
    if (!_valid || _busy) return;
    final scope = VelvetScope.of(context);
    final navigator = Navigator.of(context);
    final form = _form.copyWith(
      interval: _int(_interval),
      endAfter: _form.endKind == EndKind.after ? _int(_after) : null,
    );
    final rule = formToRule(form, _start.ymd);
    final when = partsToWhen(_start, tz.local);
    setState(() {
      _busy = true;
      _error = null;
    });
    try {
      scope.engine.checkRepeat(rule, when, widget.deadline);
    } on VelvetException catch (e) {
      if (!mounted) return;
      setState(() {
        _busy = false;
        _error = errorSentence(e);
      });
      return;
    } on Object {
      if (!mounted) return;
      setState(() {
        _busy = false;
        _error = 'Couldn\'t check this repeat';
      });
      return;
    }
    navigator.pop(RepeatResult(rule, when));
  }

  /// Today by the app's clock, for the pickers' "today" ring.
  DateTime _today() =>
      parseYmd(todayYmd(VelvetScope.of(context).clock.now(), tz.local));

  Future<void> _pickStart() async {
    final picked = await showDatePicker(
      context: context,
      initialDate: clampPickable(parseYmd(_start.ymd)),
      currentDate: _today(),
      firstDate: firstPickable,
      lastDate: lastPickable,
    );
    if (picked == null || !mounted) return;
    final ymd = formatYmd(picked);
    setState(() {
      // Carry along what the person has not touched: the auto-preselected
      // weekday and the default end date follow the start.
      final oldDay = weekdayCodes[weekdayIndexOf(_start.ymd)];
      var f = _form;
      if (f.weekdays.length == 1 && f.weekdays.first == oldDay) {
        f = f.copyWith(weekdays: [weekdayCodes[weekdayIndexOf(ymd)]]);
      }
      if (!_endOnTouched) f = f.copyWith(endOn: addMonths(ymd, 3));
      _form = f;
      _start = _start.withYmd(ymd);
      _error = null;
    });
  }

  Future<void> _pickEnd() async {
    final picked = await showDatePicker(
      context: context,
      initialDate: clampPickable(parseYmd(_form.endOn)),
      currentDate: _today(),
      firstDate: firstPickable,
      lastDate: lastPickable,
    );
    if (picked == null || !mounted) return;
    _endOnTouched = true;
    _set(_form.copyWith(endOn: formatYmd(picked), endKind: EndKind.on));
  }

  Future<void> _pickTime() async {
    final scope = VelvetScope.of(context);
    final now = tz.TZDateTime.from(scope.clock.now(), tz.local);
    final has = _start.hour != null && _start.minute != null;
    final t = await showTimePicker(
      context: context,
      helpText: 'Select time',
      initialTime: has
          ? TimeOfDay(hour: _start.hour!, minute: _start.minute!)
          : nextWholeHour(now),
    );
    if (t == null || !mounted) return;
    setState(() {
      _start = _start.withTime(t.hour, t.minute);
      _error = null;
    });
  }

  /// "December 4", plus the year when it is not the current one.
  String _startLabel(int year) {
    final p = parseYmd(_start.ymd);
    final base = '${monthNames[p.month - 1]} ${p.day}';
    return p.year == year ? base : '$base, ${p.year}';
  }

  @override
  Widget build(BuildContext context) {
    final s = Theme.of(context).colorScheme;
    final page = cardColor(s);
    final plural = _form.interval != 1;
    final loc = MaterialLocalizations.of(context);
    final now = tz.TZDateTime.from(
      VelvetScope.of(context).clock.now(),
      tz.local,
    );
    final hasTime = _start.hour != null && _start.minute != null;
    final end = parseYmd(_form.endOn);
    const gap = SizedBox(height: 16);
    const divider = Divider(height: 1, thickness: 1);
    Widget section(List<Widget> children) => Padding(
      padding: const EdgeInsets.fromLTRB(24, 16, 24, 16),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: children,
      ),
    );
    const labelStyle = TextStyle(fontSize: 16, fontWeight: FontWeight.w500);
    return Scaffold(
      backgroundColor: page,
      appBar: AppBar(
        backgroundColor: page,
        leading: BackButton(onPressed: () => Navigator.of(context).pop()),
        title: const Text('Repeats'),
        actions: [
          TextButton(
            onPressed: _valid && !_busy ? _done : null,
            child: const Text('Done'),
          ),
          const SizedBox(width: 8),
        ],
      ),
      body: ListView(
        children: [
          section([
            const Text('Every', style: labelStyle),
            const SizedBox(height: 8),
            Row(
              children: [
                _NumberBox(
                  child: TextField(
                    key: const Key('repeat-interval'),
                    controller: _interval,
                    keyboardType: TextInputType.number,
                    textAlign: TextAlign.center,
                    decoration: const InputDecoration(
                      border: OutlineInputBorder(),
                    ),
                    onChanged: (_) => setState(() {
                      final n = _int(_interval);
                      if (n != null) _form = _form.copyWith(interval: n);
                      _error = null;
                    }),
                  ),
                ),
                const SizedBox(width: 8),
                Expanded(
                  child: _OutlinedBox(
                    child: DropdownButtonHideUnderline(
                      child: DropdownButton<FreqDto>(
                        key: const Key('repeat-freq'),
                        isExpanded: true,
                        value: _form.freq,
                        onChanged: (f) => f == null ? null : _changeFreq(f),
                        items: [
                          for (final (f, u) in const [
                            (FreqDto.daily, 'day'),
                            (FreqDto.weekly, 'week'),
                            (FreqDto.monthly, 'month'),
                            (FreqDto.yearly, 'year'),
                          ])
                            DropdownMenuItem(
                              value: f,
                              child: Text(plural ? '${u}s' : u),
                            ),
                        ],
                      ),
                    ),
                  ),
                ),
              ],
            ),
            if (_form.freq == FreqDto.weekly) ...[
              gap,
              Row(
                mainAxisAlignment: MainAxisAlignment.spaceBetween,
                children: [
                  for (var i = 0; i < 7; i++)
                    _DayCircle(
                      letter: weekdayNames[i][0],
                      label: weekdayNames[i],
                      selected: _form.weekdays.contains(weekdayCodes[i]),
                      onTap: () {
                        final w = weekdayCodes[i];
                        final cur = [..._form.weekdays];
                        cur.contains(w) ? cur.remove(w) : cur.add(w);
                        _set(_form.copyWith(weekdays: cur));
                      },
                    ),
                ],
              ),
            ],
            if (_form.freq == FreqDto.monthly) ...[
              const SizedBox(height: 8),
              RadioGroup<MonthlyKind>(
                groupValue: _form.monthlyKind,
                onChanged: (k) =>
                    k == null ? null : _set(_form.copyWith(monthlyKind: k)),
                child: Column(
                  children: [
                    _RadioRow<MonthlyKind>(
                      value: MonthlyKind.day,
                      semanticLabel:
                          'Monthly on day ${monthDayOf(_form, _start.ymd)}',
                      onSelect: () =>
                          _set(_form.copyWith(monthlyKind: MonthlyKind.day)),
                      child: _OutlinedBox(
                        child: Text('Day ${monthDayOf(_form, _start.ymd)}'),
                      ),
                    ),
                    _RadioRow<MonthlyKind>(
                      value: MonthlyKind.nth,
                      semanticLabel: 'Monthly on ${nthLabel(_start.ymd)}',
                      onSelect: () =>
                          _set(_form.copyWith(monthlyKind: MonthlyKind.nth)),
                      child: _OutlinedBox(child: Text(nthLabel(_start.ymd))),
                    ),
                  ],
                ),
              ),
            ],
            gap,
            _OutlinedBox(
              onTap: _pickTime,
              semanticLabel: hasTime ? null : 'Set time',
              trailing: hasTime
                  ? IconButton(
                      tooltip: 'Clear time',
                      icon: const Icon(Icons.close),
                      onPressed: () => setState(() {
                        _start = _start.withoutTime();
                        _error = null;
                      }),
                    )
                  : null,
              child: Text(
                hasTime
                    ? loc.formatTimeOfDay(
                        TimeOfDay(hour: _start.hour!, minute: _start.minute!),
                      )
                    : 'Set time',
                style: hasTime ? null : TextStyle(color: s.onSurfaceVariant),
              ),
            ),
          ]),
          divider,
          section([
            const Text('Starts', style: labelStyle),
            const SizedBox(height: 8),
            _OutlinedBox(
              key: const Key('repeat-start'),
              onTap: _pickStart,
              semanticLabel: 'Starts',
              child: Text(_startLabel(now.year)),
            ),
          ]),
          divider,
          section([
            const Text('Ends', style: labelStyle),
            RadioGroup<EndKind>(
              groupValue: _form.endKind,
              onChanged: (k) =>
                  k == null ? null : _set(_form.copyWith(endKind: k)),
              child: Column(
                children: [
                  _RadioRow<EndKind>(
                    value: EndKind.never,
                    semanticLabel: 'Recurrence never ends',
                    label: 'Never',
                    onSelect: () =>
                        _set(_form.copyWith(endKind: EndKind.never)),
                  ),
                  _RadioRow<EndKind>(
                    value: EndKind.on,
                    semanticLabel: 'Recurrence ends on a specific date',
                    label: 'On',
                    onSelect: () => _set(_form.copyWith(endKind: EndKind.on)),
                    child: _OutlinedBox(
                      key: const Key('repeat-end-on'),
                      onTap: _pickEnd,
                      semanticLabel: 'Ends on',
                      child: Text(
                        mediumDateLabel(end.year, end.month, end.day),
                      ),
                    ),
                  ),
                  _RadioRow<EndKind>(
                    value: EndKind.after,
                    semanticLabel:
                        'Recurrence ends after a specific number of occurrences',
                    label: 'After',
                    onSelect: () =>
                        _set(_form.copyWith(endKind: EndKind.after)),
                    child: Row(
                      children: [
                        _NumberBox(
                          child: TextField(
                            key: const Key('repeat-after'),
                            controller: _after,
                            keyboardType: TextInputType.number,
                            textAlign: TextAlign.center,
                            decoration: const InputDecoration(
                              border: OutlineInputBorder(),
                            ),
                            onTap: () => setState(
                              () => _form = _form.copyWith(
                                endKind: EndKind.after,
                              ),
                            ),
                            onChanged: (_) => setState(() {
                              _form = _form.copyWith(endKind: EndKind.after);
                              _error = null;
                            }),
                          ),
                        ),
                        const SizedBox(width: 12),
                        const Flexible(child: Text('occurrences')),
                      ],
                    ),
                  ),
                ],
              ),
            ),
            if (_error != null)
              Padding(
                padding: const EdgeInsets.only(top: 8),
                child: Text(
                  _error!,
                  style: TextStyle(color: s.error, fontSize: 14),
                ),
              ),
          ]),
        ],
      ),
    );
  }
}

/// The box of a number field: 52dp high and 64dp wide at normal text size,
/// growing with the text scale so the digits are not clipped.
class _NumberBox extends StatelessWidget {
  const _NumberBox({required this.child});

  final Widget child;

  @override
  Widget build(BuildContext context) {
    final scaler = MediaQuery.textScalerOf(context);
    return SizedBox(
      width: max(64, scaler.scale(40) + 24),
      height: max(52, scaler.scale(24) + 28),
      child: child,
    );
  }
}

/// A 52dp outlined box, as Google's Repeats fields: tappable when [onTap] is
/// set, with an optional trailing widget (a clear button).
class _OutlinedBox extends StatelessWidget {
  const _OutlinedBox({
    super.key,
    required this.child,
    this.onTap,
    this.trailing,
    this.semanticLabel,
  });

  final Widget child;
  final VoidCallback? onTap;
  final Widget? trailing;
  final String? semanticLabel;

  @override
  Widget build(BuildContext context) {
    final s = Theme.of(context).colorScheme;
    final radius = BorderRadius.circular(4);
    Widget box = Container(
      constraints: const BoxConstraints(minHeight: 52),
      padding: const EdgeInsets.only(left: 16),
      decoration: BoxDecoration(
        borderRadius: radius,
        border: Border.all(color: s.outline),
      ),
      child: Row(
        children: [
          Expanded(
            child: Align(alignment: Alignment.centerLeft, child: child),
          ),
          if (trailing != null) trailing! else const SizedBox(width: 16),
        ],
      ),
    );
    if (onTap != null) {
      box = Stack(
        children: [
          box,
          Positioned.fill(
            child: Material(
              type: MaterialType.transparency,
              child: InkWell(
                borderRadius: radius,
                onTap: onTap,
                // Leave the trailing clear button its own taps.
                child: trailing == null
                    ? null
                    : Align(
                        alignment: Alignment.centerRight,
                        child: SizedBox(width: 56, height: 52),
                      ),
              ),
            ),
          ),
          if (trailing != null)
            Positioned(right: 0, top: 0, bottom: 0, child: trailing!),
        ],
      );
      box = Semantics(
        button: true,
        label: semanticLabel,
        container: true,
        child: box,
      );
    }
    return box;
  }
}

/// A radio at the section's start edge with its label (and field) beside it.
class _RadioRow<T> extends StatelessWidget {
  const _RadioRow({
    required this.value,
    required this.semanticLabel,
    required this.onSelect,
    this.label,
    this.child,
  });

  final T value;
  final String semanticLabel;
  final VoidCallback onSelect;
  final String? label;
  final Widget? child;

  @override
  Widget build(BuildContext context) {
    return GestureDetector(
      behavior: HitTestBehavior.opaque,
      onTap: onSelect,
      child: Padding(
        padding: const EdgeInsets.symmetric(vertical: 4),
        child: Row(
          children: [
            // 40dp wide, with the 48dp radio's left edge pulled 8dp into the
            // section padding so the radio sits at the start edge.
            Semantics(
              label: semanticLabel,
              child: SizedBox(
                width: 40,
                height: 48,
                child: OverflowBox(
                  maxWidth: 48,
                  alignment: Alignment.centerRight,
                  child: Radio<T>(value: value),
                ),
              ),
            ),
            if (label != null)
              // At least 42dp wide (so the fields line up), wider when the
              // scaled text needs it; at least 48dp high.
              ConstrainedBox(
                constraints: BoxConstraints(
                  minWidth: child == null ? 0 : 42,
                  minHeight: 48,
                ),
                child: Align(
                  alignment: Alignment.centerLeft,
                  child: Text(label!, style: const TextStyle(fontSize: 16)),
                ),
              ),
            if (child != null) Expanded(child: child!),
          ],
        ),
      ),
    );
  }
}

class _DayCircle extends StatelessWidget {
  const _DayCircle({
    required this.letter,
    required this.label,
    required this.selected,
    required this.onTap,
  });

  final String letter;
  final String label;
  final bool selected;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    final s = Theme.of(context).colorScheme;
    return Semantics(
      label: label,
      selected: selected,
      button: true,
      excludeSemantics: true,
      child: InkResponse(
        onTap: onTap,
        radius: 24,
        child: Container(
          width: 40,
          height: 40,
          alignment: Alignment.center,
          decoration: BoxDecoration(
            shape: BoxShape.circle,
            color: selected ? s.primary : Colors.transparent,
            border: Border.all(color: selected ? s.primary : s.outlineVariant),
          ),
          child: Text(
            letter,
            style: TextStyle(color: selected ? s.onPrimary : s.onSurface),
          ),
        ),
      ),
    );
  }
}
