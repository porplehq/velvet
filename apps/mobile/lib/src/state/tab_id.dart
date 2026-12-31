import 'package:flutter/foundation.dart';

import '../rust/api/types.dart';

/// The Agenda tab's id.
const agendaTabId = 'agenda';

/// The Starred tab's id.
const starredTabId = 'starred';

/// How a home tab is stored in the settings: `agenda`, `starred`, `my`, or
/// `list:` and the list's name. [list] is null for the Starred tab; the
/// Agenda's is [agendaTabId]. Ids, not positions, so a tab added before the
/// lists leaves saved values meaning what they did.
String tabIdOf(ListKeyDto? list) => switch (list) {
  null => starredTabId,
  ListKeyDto_MyTasks() => 'my',
  ListKeyDto_Named(:final field0) => 'list:$field0',
};

/// A home tab (its [tabIdOf]) that something outside the home screen asks it to
/// show. The home screen takes it, and sets it back to null.
final askedTab = ValueNotifier<String?>(null);
