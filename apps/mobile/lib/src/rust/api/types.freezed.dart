// GENERATED CODE - DO NOT MODIFY BY HAND
// coverage:ignore-file
// ignore_for_file: type=lint
// ignore_for_file: unused_element, deprecated_member_use, deprecated_member_use_from_same_package, use_function_type_syntax_for_parameters, unnecessary_const, avoid_init_to_null, invalid_override_different_default_values_named, prefer_expression_function_bodies, annotate_overrides, invalid_annotation_target, unnecessary_question_mark

part of 'types.dart';

// **************************************************************************
// FreezedGenerator
// **************************************************************************

// dart format off
T _$identity<T>(T value) => value;
/// @nodoc
mixin _$CommandDto {





@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is CommandDto);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
  return 'CommandDto()';
}


}

/// @nodoc
class $CommandDtoCopyWith<$Res>  {
$CommandDtoCopyWith(CommandDto _, $Res Function(CommandDto) __);
}


/// Adds pattern-matching-related methods to [CommandDto].
extension CommandDtoPatterns on CommandDto {
/// A variant of `map` that fallback to returning `orElse`.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case _:
///     return orElse();
/// }
/// ```

@optionalTypeArgs TResult maybeMap<TResult extends Object?>({TResult Function( CommandDto_CreateList value)?  createList,TResult Function( CommandDto_RenameList value)?  renameList,TResult Function( CommandDto_DeleteList value)?  deleteList,TResult Function( CommandDto_MoveList value)?  moveList,TResult Function( CommandDto_SetListSort value)?  setListSort,TResult Function( CommandDto_RenameTag value)?  renameTag,TResult Function( CommandDto_DeleteTag value)?  deleteTag,TResult Function( CommandDto_SetStarredSort value)?  setStarredSort,TResult Function( CommandDto_AddTask value)?  addTask,TResult Function( CommandDto_UpdateTask value)?  updateTask,TResult Function( CommandDto_MoveTask value)?  moveTask,TResult Function( CommandDto_Complete value)?  complete,TResult Function( CommandDto_CompleteReminded value)?  completeReminded,TResult Function( CommandDto_Uncomplete value)?  uncomplete,TResult Function( CommandDto_DeleteTask value)?  deleteTask,TResult Function( CommandDto_DeleteCompleted value)?  deleteCompleted,TResult Function( CommandDto_Undo value)?  undo,TResult Function( CommandDto_ImportGoogle value)?  importGoogle,TResult Function( CommandDto_ExportJson value)?  exportJson,TResult Function( CommandDto_ExportTaskwarrior value)?  exportTaskwarrior,TResult Function( CommandDto_PreviewTaskwarriorImport value)?  previewTaskwarriorImport,TResult Function( CommandDto_ImportTaskwarrior value)?  importTaskwarrior,TResult Function( CommandDto_PreviewImport value)?  previewImport,TResult Function( CommandDto_ImportTasks value)?  importTasks,required TResult orElse(),}){
final _that = this;
switch (_that) {
case CommandDto_CreateList() when createList != null:
return createList(_that);case CommandDto_RenameList() when renameList != null:
return renameList(_that);case CommandDto_DeleteList() when deleteList != null:
return deleteList(_that);case CommandDto_MoveList() when moveList != null:
return moveList(_that);case CommandDto_SetListSort() when setListSort != null:
return setListSort(_that);case CommandDto_RenameTag() when renameTag != null:
return renameTag(_that);case CommandDto_DeleteTag() when deleteTag != null:
return deleteTag(_that);case CommandDto_SetStarredSort() when setStarredSort != null:
return setStarredSort(_that);case CommandDto_AddTask() when addTask != null:
return addTask(_that);case CommandDto_UpdateTask() when updateTask != null:
return updateTask(_that);case CommandDto_MoveTask() when moveTask != null:
return moveTask(_that);case CommandDto_Complete() when complete != null:
return complete(_that);case CommandDto_CompleteReminded() when completeReminded != null:
return completeReminded(_that);case CommandDto_Uncomplete() when uncomplete != null:
return uncomplete(_that);case CommandDto_DeleteTask() when deleteTask != null:
return deleteTask(_that);case CommandDto_DeleteCompleted() when deleteCompleted != null:
return deleteCompleted(_that);case CommandDto_Undo() when undo != null:
return undo(_that);case CommandDto_ImportGoogle() when importGoogle != null:
return importGoogle(_that);case CommandDto_ExportJson() when exportJson != null:
return exportJson(_that);case CommandDto_ExportTaskwarrior() when exportTaskwarrior != null:
return exportTaskwarrior(_that);case CommandDto_PreviewTaskwarriorImport() when previewTaskwarriorImport != null:
return previewTaskwarriorImport(_that);case CommandDto_ImportTaskwarrior() when importTaskwarrior != null:
return importTaskwarrior(_that);case CommandDto_PreviewImport() when previewImport != null:
return previewImport(_that);case CommandDto_ImportTasks() when importTasks != null:
return importTasks(_that);case _:
  return orElse();

}
}
/// A `switch`-like method, using callbacks.
///
/// Callbacks receives the raw object, upcasted.
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case final Subclass2 value:
///     return ...;
/// }
/// ```

@optionalTypeArgs TResult map<TResult extends Object?>({required TResult Function( CommandDto_CreateList value)  createList,required TResult Function( CommandDto_RenameList value)  renameList,required TResult Function( CommandDto_DeleteList value)  deleteList,required TResult Function( CommandDto_MoveList value)  moveList,required TResult Function( CommandDto_SetListSort value)  setListSort,required TResult Function( CommandDto_RenameTag value)  renameTag,required TResult Function( CommandDto_DeleteTag value)  deleteTag,required TResult Function( CommandDto_SetStarredSort value)  setStarredSort,required TResult Function( CommandDto_AddTask value)  addTask,required TResult Function( CommandDto_UpdateTask value)  updateTask,required TResult Function( CommandDto_MoveTask value)  moveTask,required TResult Function( CommandDto_Complete value)  complete,required TResult Function( CommandDto_CompleteReminded value)  completeReminded,required TResult Function( CommandDto_Uncomplete value)  uncomplete,required TResult Function( CommandDto_DeleteTask value)  deleteTask,required TResult Function( CommandDto_DeleteCompleted value)  deleteCompleted,required TResult Function( CommandDto_Undo value)  undo,required TResult Function( CommandDto_ImportGoogle value)  importGoogle,required TResult Function( CommandDto_ExportJson value)  exportJson,required TResult Function( CommandDto_ExportTaskwarrior value)  exportTaskwarrior,required TResult Function( CommandDto_PreviewTaskwarriorImport value)  previewTaskwarriorImport,required TResult Function( CommandDto_ImportTaskwarrior value)  importTaskwarrior,required TResult Function( CommandDto_PreviewImport value)  previewImport,required TResult Function( CommandDto_ImportTasks value)  importTasks,}){
final _that = this;
switch (_that) {
case CommandDto_CreateList():
return createList(_that);case CommandDto_RenameList():
return renameList(_that);case CommandDto_DeleteList():
return deleteList(_that);case CommandDto_MoveList():
return moveList(_that);case CommandDto_SetListSort():
return setListSort(_that);case CommandDto_RenameTag():
return renameTag(_that);case CommandDto_DeleteTag():
return deleteTag(_that);case CommandDto_SetStarredSort():
return setStarredSort(_that);case CommandDto_AddTask():
return addTask(_that);case CommandDto_UpdateTask():
return updateTask(_that);case CommandDto_MoveTask():
return moveTask(_that);case CommandDto_Complete():
return complete(_that);case CommandDto_CompleteReminded():
return completeReminded(_that);case CommandDto_Uncomplete():
return uncomplete(_that);case CommandDto_DeleteTask():
return deleteTask(_that);case CommandDto_DeleteCompleted():
return deleteCompleted(_that);case CommandDto_Undo():
return undo(_that);case CommandDto_ImportGoogle():
return importGoogle(_that);case CommandDto_ExportJson():
return exportJson(_that);case CommandDto_ExportTaskwarrior():
return exportTaskwarrior(_that);case CommandDto_PreviewTaskwarriorImport():
return previewTaskwarriorImport(_that);case CommandDto_ImportTaskwarrior():
return importTaskwarrior(_that);case CommandDto_PreviewImport():
return previewImport(_that);case CommandDto_ImportTasks():
return importTasks(_that);}
}
/// A variant of `map` that fallback to returning `null`.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case _:
///     return null;
/// }
/// ```

@optionalTypeArgs TResult? mapOrNull<TResult extends Object?>({TResult? Function( CommandDto_CreateList value)?  createList,TResult? Function( CommandDto_RenameList value)?  renameList,TResult? Function( CommandDto_DeleteList value)?  deleteList,TResult? Function( CommandDto_MoveList value)?  moveList,TResult? Function( CommandDto_SetListSort value)?  setListSort,TResult? Function( CommandDto_RenameTag value)?  renameTag,TResult? Function( CommandDto_DeleteTag value)?  deleteTag,TResult? Function( CommandDto_SetStarredSort value)?  setStarredSort,TResult? Function( CommandDto_AddTask value)?  addTask,TResult? Function( CommandDto_UpdateTask value)?  updateTask,TResult? Function( CommandDto_MoveTask value)?  moveTask,TResult? Function( CommandDto_Complete value)?  complete,TResult? Function( CommandDto_CompleteReminded value)?  completeReminded,TResult? Function( CommandDto_Uncomplete value)?  uncomplete,TResult? Function( CommandDto_DeleteTask value)?  deleteTask,TResult? Function( CommandDto_DeleteCompleted value)?  deleteCompleted,TResult? Function( CommandDto_Undo value)?  undo,TResult? Function( CommandDto_ImportGoogle value)?  importGoogle,TResult? Function( CommandDto_ExportJson value)?  exportJson,TResult? Function( CommandDto_ExportTaskwarrior value)?  exportTaskwarrior,TResult? Function( CommandDto_PreviewTaskwarriorImport value)?  previewTaskwarriorImport,TResult? Function( CommandDto_ImportTaskwarrior value)?  importTaskwarrior,TResult? Function( CommandDto_PreviewImport value)?  previewImport,TResult? Function( CommandDto_ImportTasks value)?  importTasks,}){
final _that = this;
switch (_that) {
case CommandDto_CreateList() when createList != null:
return createList(_that);case CommandDto_RenameList() when renameList != null:
return renameList(_that);case CommandDto_DeleteList() when deleteList != null:
return deleteList(_that);case CommandDto_MoveList() when moveList != null:
return moveList(_that);case CommandDto_SetListSort() when setListSort != null:
return setListSort(_that);case CommandDto_RenameTag() when renameTag != null:
return renameTag(_that);case CommandDto_DeleteTag() when deleteTag != null:
return deleteTag(_that);case CommandDto_SetStarredSort() when setStarredSort != null:
return setStarredSort(_that);case CommandDto_AddTask() when addTask != null:
return addTask(_that);case CommandDto_UpdateTask() when updateTask != null:
return updateTask(_that);case CommandDto_MoveTask() when moveTask != null:
return moveTask(_that);case CommandDto_Complete() when complete != null:
return complete(_that);case CommandDto_CompleteReminded() when completeReminded != null:
return completeReminded(_that);case CommandDto_Uncomplete() when uncomplete != null:
return uncomplete(_that);case CommandDto_DeleteTask() when deleteTask != null:
return deleteTask(_that);case CommandDto_DeleteCompleted() when deleteCompleted != null:
return deleteCompleted(_that);case CommandDto_Undo() when undo != null:
return undo(_that);case CommandDto_ImportGoogle() when importGoogle != null:
return importGoogle(_that);case CommandDto_ExportJson() when exportJson != null:
return exportJson(_that);case CommandDto_ExportTaskwarrior() when exportTaskwarrior != null:
return exportTaskwarrior(_that);case CommandDto_PreviewTaskwarriorImport() when previewTaskwarriorImport != null:
return previewTaskwarriorImport(_that);case CommandDto_ImportTaskwarrior() when importTaskwarrior != null:
return importTaskwarrior(_that);case CommandDto_PreviewImport() when previewImport != null:
return previewImport(_that);case CommandDto_ImportTasks() when importTasks != null:
return importTasks(_that);case _:
  return null;

}
}
/// A variant of `when` that fallback to an `orElse` callback.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case _:
///     return orElse();
/// }
/// ```

@optionalTypeArgs TResult maybeWhen<TResult extends Object?>({TResult Function( String name)?  createList,TResult Function( ListKeyDto list,  String name)?  renameList,TResult Function( ListKeyDto list)?  deleteList,TResult Function( ListKeyDto list,  int toIndex)?  moveList,TResult Function( ListKeyDto list,  SortModeDto sort)?  setListSort,TResult Function( String tag,  String name,  bool merge)?  renameTag,TResult Function( String tag)?  deleteTag,TResult Function( SortModeDto sort)?  setStarredSort,TResult Function( NewTaskDto field0)?  addTask,TResult Function( String id,  TaskPatchDto patch)?  updateTask,TResult Function( String id,  MoveToDto to)?  moveTask,TResult Function( String id)?  complete,TResult Function( String id,  PlatformInt64 fireAt)?  completeReminded,TResult Function( String id)?  uncomplete,TResult Function( String id)?  deleteTask,TResult Function( ListKeyDto list)?  deleteCompleted,TResult Function()?  undo,TResult Function( String json)?  importGoogle,TResult Function()?  exportJson,TResult Function()?  exportTaskwarrior,TResult Function( String json)?  previewTaskwarriorImport,TResult Function( String json)?  importTaskwarrior,TResult Function( ImportSourceDto source,  String data,  bool completed)?  previewImport,TResult Function( ImportSourceDto source,  String data,  bool completed)?  importTasks,required TResult orElse(),}) {final _that = this;
switch (_that) {
case CommandDto_CreateList() when createList != null:
return createList(_that.name);case CommandDto_RenameList() when renameList != null:
return renameList(_that.list,_that.name);case CommandDto_DeleteList() when deleteList != null:
return deleteList(_that.list);case CommandDto_MoveList() when moveList != null:
return moveList(_that.list,_that.toIndex);case CommandDto_SetListSort() when setListSort != null:
return setListSort(_that.list,_that.sort);case CommandDto_RenameTag() when renameTag != null:
return renameTag(_that.tag,_that.name,_that.merge);case CommandDto_DeleteTag() when deleteTag != null:
return deleteTag(_that.tag);case CommandDto_SetStarredSort() when setStarredSort != null:
return setStarredSort(_that.sort);case CommandDto_AddTask() when addTask != null:
return addTask(_that.field0);case CommandDto_UpdateTask() when updateTask != null:
return updateTask(_that.id,_that.patch);case CommandDto_MoveTask() when moveTask != null:
return moveTask(_that.id,_that.to);case CommandDto_Complete() when complete != null:
return complete(_that.id);case CommandDto_CompleteReminded() when completeReminded != null:
return completeReminded(_that.id,_that.fireAt);case CommandDto_Uncomplete() when uncomplete != null:
return uncomplete(_that.id);case CommandDto_DeleteTask() when deleteTask != null:
return deleteTask(_that.id);case CommandDto_DeleteCompleted() when deleteCompleted != null:
return deleteCompleted(_that.list);case CommandDto_Undo() when undo != null:
return undo();case CommandDto_ImportGoogle() when importGoogle != null:
return importGoogle(_that.json);case CommandDto_ExportJson() when exportJson != null:
return exportJson();case CommandDto_ExportTaskwarrior() when exportTaskwarrior != null:
return exportTaskwarrior();case CommandDto_PreviewTaskwarriorImport() when previewTaskwarriorImport != null:
return previewTaskwarriorImport(_that.json);case CommandDto_ImportTaskwarrior() when importTaskwarrior != null:
return importTaskwarrior(_that.json);case CommandDto_PreviewImport() when previewImport != null:
return previewImport(_that.source,_that.data,_that.completed);case CommandDto_ImportTasks() when importTasks != null:
return importTasks(_that.source,_that.data,_that.completed);case _:
  return orElse();

}
}
/// A `switch`-like method, using callbacks.
///
/// As opposed to `map`, this offers destructuring.
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case Subclass2(:final field2):
///     return ...;
/// }
/// ```

@optionalTypeArgs TResult when<TResult extends Object?>({required TResult Function( String name)  createList,required TResult Function( ListKeyDto list,  String name)  renameList,required TResult Function( ListKeyDto list)  deleteList,required TResult Function( ListKeyDto list,  int toIndex)  moveList,required TResult Function( ListKeyDto list,  SortModeDto sort)  setListSort,required TResult Function( String tag,  String name,  bool merge)  renameTag,required TResult Function( String tag)  deleteTag,required TResult Function( SortModeDto sort)  setStarredSort,required TResult Function( NewTaskDto field0)  addTask,required TResult Function( String id,  TaskPatchDto patch)  updateTask,required TResult Function( String id,  MoveToDto to)  moveTask,required TResult Function( String id)  complete,required TResult Function( String id,  PlatformInt64 fireAt)  completeReminded,required TResult Function( String id)  uncomplete,required TResult Function( String id)  deleteTask,required TResult Function( ListKeyDto list)  deleteCompleted,required TResult Function()  undo,required TResult Function( String json)  importGoogle,required TResult Function()  exportJson,required TResult Function()  exportTaskwarrior,required TResult Function( String json)  previewTaskwarriorImport,required TResult Function( String json)  importTaskwarrior,required TResult Function( ImportSourceDto source,  String data,  bool completed)  previewImport,required TResult Function( ImportSourceDto source,  String data,  bool completed)  importTasks,}) {final _that = this;
switch (_that) {
case CommandDto_CreateList():
return createList(_that.name);case CommandDto_RenameList():
return renameList(_that.list,_that.name);case CommandDto_DeleteList():
return deleteList(_that.list);case CommandDto_MoveList():
return moveList(_that.list,_that.toIndex);case CommandDto_SetListSort():
return setListSort(_that.list,_that.sort);case CommandDto_RenameTag():
return renameTag(_that.tag,_that.name,_that.merge);case CommandDto_DeleteTag():
return deleteTag(_that.tag);case CommandDto_SetStarredSort():
return setStarredSort(_that.sort);case CommandDto_AddTask():
return addTask(_that.field0);case CommandDto_UpdateTask():
return updateTask(_that.id,_that.patch);case CommandDto_MoveTask():
return moveTask(_that.id,_that.to);case CommandDto_Complete():
return complete(_that.id);case CommandDto_CompleteReminded():
return completeReminded(_that.id,_that.fireAt);case CommandDto_Uncomplete():
return uncomplete(_that.id);case CommandDto_DeleteTask():
return deleteTask(_that.id);case CommandDto_DeleteCompleted():
return deleteCompleted(_that.list);case CommandDto_Undo():
return undo();case CommandDto_ImportGoogle():
return importGoogle(_that.json);case CommandDto_ExportJson():
return exportJson();case CommandDto_ExportTaskwarrior():
return exportTaskwarrior();case CommandDto_PreviewTaskwarriorImport():
return previewTaskwarriorImport(_that.json);case CommandDto_ImportTaskwarrior():
return importTaskwarrior(_that.json);case CommandDto_PreviewImport():
return previewImport(_that.source,_that.data,_that.completed);case CommandDto_ImportTasks():
return importTasks(_that.source,_that.data,_that.completed);}
}
/// A variant of `when` that fallback to returning `null`
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case _:
///     return null;
/// }
/// ```

@optionalTypeArgs TResult? whenOrNull<TResult extends Object?>({TResult? Function( String name)?  createList,TResult? Function( ListKeyDto list,  String name)?  renameList,TResult? Function( ListKeyDto list)?  deleteList,TResult? Function( ListKeyDto list,  int toIndex)?  moveList,TResult? Function( ListKeyDto list,  SortModeDto sort)?  setListSort,TResult? Function( String tag,  String name,  bool merge)?  renameTag,TResult? Function( String tag)?  deleteTag,TResult? Function( SortModeDto sort)?  setStarredSort,TResult? Function( NewTaskDto field0)?  addTask,TResult? Function( String id,  TaskPatchDto patch)?  updateTask,TResult? Function( String id,  MoveToDto to)?  moveTask,TResult? Function( String id)?  complete,TResult? Function( String id,  PlatformInt64 fireAt)?  completeReminded,TResult? Function( String id)?  uncomplete,TResult? Function( String id)?  deleteTask,TResult? Function( ListKeyDto list)?  deleteCompleted,TResult? Function()?  undo,TResult? Function( String json)?  importGoogle,TResult? Function()?  exportJson,TResult? Function()?  exportTaskwarrior,TResult? Function( String json)?  previewTaskwarriorImport,TResult? Function( String json)?  importTaskwarrior,TResult? Function( ImportSourceDto source,  String data,  bool completed)?  previewImport,TResult? Function( ImportSourceDto source,  String data,  bool completed)?  importTasks,}) {final _that = this;
switch (_that) {
case CommandDto_CreateList() when createList != null:
return createList(_that.name);case CommandDto_RenameList() when renameList != null:
return renameList(_that.list,_that.name);case CommandDto_DeleteList() when deleteList != null:
return deleteList(_that.list);case CommandDto_MoveList() when moveList != null:
return moveList(_that.list,_that.toIndex);case CommandDto_SetListSort() when setListSort != null:
return setListSort(_that.list,_that.sort);case CommandDto_RenameTag() when renameTag != null:
return renameTag(_that.tag,_that.name,_that.merge);case CommandDto_DeleteTag() when deleteTag != null:
return deleteTag(_that.tag);case CommandDto_SetStarredSort() when setStarredSort != null:
return setStarredSort(_that.sort);case CommandDto_AddTask() when addTask != null:
return addTask(_that.field0);case CommandDto_UpdateTask() when updateTask != null:
return updateTask(_that.id,_that.patch);case CommandDto_MoveTask() when moveTask != null:
return moveTask(_that.id,_that.to);case CommandDto_Complete() when complete != null:
return complete(_that.id);case CommandDto_CompleteReminded() when completeReminded != null:
return completeReminded(_that.id,_that.fireAt);case CommandDto_Uncomplete() when uncomplete != null:
return uncomplete(_that.id);case CommandDto_DeleteTask() when deleteTask != null:
return deleteTask(_that.id);case CommandDto_DeleteCompleted() when deleteCompleted != null:
return deleteCompleted(_that.list);case CommandDto_Undo() when undo != null:
return undo();case CommandDto_ImportGoogle() when importGoogle != null:
return importGoogle(_that.json);case CommandDto_ExportJson() when exportJson != null:
return exportJson();case CommandDto_ExportTaskwarrior() when exportTaskwarrior != null:
return exportTaskwarrior();case CommandDto_PreviewTaskwarriorImport() when previewTaskwarriorImport != null:
return previewTaskwarriorImport(_that.json);case CommandDto_ImportTaskwarrior() when importTaskwarrior != null:
return importTaskwarrior(_that.json);case CommandDto_PreviewImport() when previewImport != null:
return previewImport(_that.source,_that.data,_that.completed);case CommandDto_ImportTasks() when importTasks != null:
return importTasks(_that.source,_that.data,_that.completed);case _:
  return null;

}
}

}

/// @nodoc


class CommandDto_CreateList extends CommandDto {
  const CommandDto_CreateList({required this.name}): super._();
  

 final  String name;

/// Create a copy of CommandDto
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$CommandDto_CreateListCopyWith<CommandDto_CreateList> get copyWith => _$CommandDto_CreateListCopyWithImpl<CommandDto_CreateList>(this, _$identity);



@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is CommandDto_CreateList&&(identical(other.name, name) || other.name == name));
}


@override
int get hashCode => Object.hash(runtimeType,name);

@override
String toString() {
  return 'CommandDto.createList(name: $name)';
}


}

/// @nodoc
abstract mixin class $CommandDto_CreateListCopyWith<$Res> implements $CommandDtoCopyWith<$Res> {
  factory $CommandDto_CreateListCopyWith(CommandDto_CreateList value, $Res Function(CommandDto_CreateList) _then) = _$CommandDto_CreateListCopyWithImpl;
@useResult
$Res call({
 String name
});




}
/// @nodoc
class _$CommandDto_CreateListCopyWithImpl<$Res>
    implements $CommandDto_CreateListCopyWith<$Res> {
  _$CommandDto_CreateListCopyWithImpl(this._self, this._then);

  final CommandDto_CreateList _self;
  final $Res Function(CommandDto_CreateList) _then;

/// Create a copy of CommandDto
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? name = null,}) {
  return _then(CommandDto_CreateList(
name: null == name ? _self.name : name // ignore: cast_nullable_to_non_nullable
as String,
  ));
}


}

/// @nodoc


class CommandDto_RenameList extends CommandDto {
  const CommandDto_RenameList({required this.list, required this.name}): super._();
  

 final  ListKeyDto list;
 final  String name;

/// Create a copy of CommandDto
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$CommandDto_RenameListCopyWith<CommandDto_RenameList> get copyWith => _$CommandDto_RenameListCopyWithImpl<CommandDto_RenameList>(this, _$identity);



@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is CommandDto_RenameList&&(identical(other.list, list) || other.list == list)&&(identical(other.name, name) || other.name == name));
}


@override
int get hashCode => Object.hash(runtimeType,list,name);

@override
String toString() {
  return 'CommandDto.renameList(list: $list, name: $name)';
}


}

/// @nodoc
abstract mixin class $CommandDto_RenameListCopyWith<$Res> implements $CommandDtoCopyWith<$Res> {
  factory $CommandDto_RenameListCopyWith(CommandDto_RenameList value, $Res Function(CommandDto_RenameList) _then) = _$CommandDto_RenameListCopyWithImpl;
@useResult
$Res call({
 ListKeyDto list, String name
});


$ListKeyDtoCopyWith<$Res> get list;

}
/// @nodoc
class _$CommandDto_RenameListCopyWithImpl<$Res>
    implements $CommandDto_RenameListCopyWith<$Res> {
  _$CommandDto_RenameListCopyWithImpl(this._self, this._then);

  final CommandDto_RenameList _self;
  final $Res Function(CommandDto_RenameList) _then;

/// Create a copy of CommandDto
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? list = null,Object? name = null,}) {
  return _then(CommandDto_RenameList(
list: null == list ? _self.list : list // ignore: cast_nullable_to_non_nullable
as ListKeyDto,name: null == name ? _self.name : name // ignore: cast_nullable_to_non_nullable
as String,
  ));
}

/// Create a copy of CommandDto
/// with the given fields replaced by the non-null parameter values.
@override
@pragma('vm:prefer-inline')
$ListKeyDtoCopyWith<$Res> get list {
  
  return $ListKeyDtoCopyWith<$Res>(_self.list, (value) {
    return _then(_self.copyWith(list: value));
  });
}
}

/// @nodoc


class CommandDto_DeleteList extends CommandDto {
  const CommandDto_DeleteList({required this.list}): super._();
  

 final  ListKeyDto list;

/// Create a copy of CommandDto
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$CommandDto_DeleteListCopyWith<CommandDto_DeleteList> get copyWith => _$CommandDto_DeleteListCopyWithImpl<CommandDto_DeleteList>(this, _$identity);



@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is CommandDto_DeleteList&&(identical(other.list, list) || other.list == list));
}


@override
int get hashCode => Object.hash(runtimeType,list);

@override
String toString() {
  return 'CommandDto.deleteList(list: $list)';
}


}

/// @nodoc
abstract mixin class $CommandDto_DeleteListCopyWith<$Res> implements $CommandDtoCopyWith<$Res> {
  factory $CommandDto_DeleteListCopyWith(CommandDto_DeleteList value, $Res Function(CommandDto_DeleteList) _then) = _$CommandDto_DeleteListCopyWithImpl;
@useResult
$Res call({
 ListKeyDto list
});


$ListKeyDtoCopyWith<$Res> get list;

}
/// @nodoc
class _$CommandDto_DeleteListCopyWithImpl<$Res>
    implements $CommandDto_DeleteListCopyWith<$Res> {
  _$CommandDto_DeleteListCopyWithImpl(this._self, this._then);

  final CommandDto_DeleteList _self;
  final $Res Function(CommandDto_DeleteList) _then;

/// Create a copy of CommandDto
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? list = null,}) {
  return _then(CommandDto_DeleteList(
list: null == list ? _self.list : list // ignore: cast_nullable_to_non_nullable
as ListKeyDto,
  ));
}

/// Create a copy of CommandDto
/// with the given fields replaced by the non-null parameter values.
@override
@pragma('vm:prefer-inline')
$ListKeyDtoCopyWith<$Res> get list {
  
  return $ListKeyDtoCopyWith<$Res>(_self.list, (value) {
    return _then(_self.copyWith(list: value));
  });
}
}

/// @nodoc


class CommandDto_MoveList extends CommandDto {
  const CommandDto_MoveList({required this.list, required this.toIndex}): super._();
  

 final  ListKeyDto list;
 final  int toIndex;

/// Create a copy of CommandDto
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$CommandDto_MoveListCopyWith<CommandDto_MoveList> get copyWith => _$CommandDto_MoveListCopyWithImpl<CommandDto_MoveList>(this, _$identity);



@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is CommandDto_MoveList&&(identical(other.list, list) || other.list == list)&&(identical(other.toIndex, toIndex) || other.toIndex == toIndex));
}


@override
int get hashCode => Object.hash(runtimeType,list,toIndex);

@override
String toString() {
  return 'CommandDto.moveList(list: $list, toIndex: $toIndex)';
}


}

/// @nodoc
abstract mixin class $CommandDto_MoveListCopyWith<$Res> implements $CommandDtoCopyWith<$Res> {
  factory $CommandDto_MoveListCopyWith(CommandDto_MoveList value, $Res Function(CommandDto_MoveList) _then) = _$CommandDto_MoveListCopyWithImpl;
@useResult
$Res call({
 ListKeyDto list, int toIndex
});


$ListKeyDtoCopyWith<$Res> get list;

}
/// @nodoc
class _$CommandDto_MoveListCopyWithImpl<$Res>
    implements $CommandDto_MoveListCopyWith<$Res> {
  _$CommandDto_MoveListCopyWithImpl(this._self, this._then);

  final CommandDto_MoveList _self;
  final $Res Function(CommandDto_MoveList) _then;

/// Create a copy of CommandDto
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? list = null,Object? toIndex = null,}) {
  return _then(CommandDto_MoveList(
list: null == list ? _self.list : list // ignore: cast_nullable_to_non_nullable
as ListKeyDto,toIndex: null == toIndex ? _self.toIndex : toIndex // ignore: cast_nullable_to_non_nullable
as int,
  ));
}

/// Create a copy of CommandDto
/// with the given fields replaced by the non-null parameter values.
@override
@pragma('vm:prefer-inline')
$ListKeyDtoCopyWith<$Res> get list {
  
  return $ListKeyDtoCopyWith<$Res>(_self.list, (value) {
    return _then(_self.copyWith(list: value));
  });
}
}

/// @nodoc


class CommandDto_SetListSort extends CommandDto {
  const CommandDto_SetListSort({required this.list, required this.sort}): super._();
  

 final  ListKeyDto list;
 final  SortModeDto sort;

/// Create a copy of CommandDto
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$CommandDto_SetListSortCopyWith<CommandDto_SetListSort> get copyWith => _$CommandDto_SetListSortCopyWithImpl<CommandDto_SetListSort>(this, _$identity);



@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is CommandDto_SetListSort&&(identical(other.list, list) || other.list == list)&&(identical(other.sort, sort) || other.sort == sort));
}


@override
int get hashCode => Object.hash(runtimeType,list,sort);

@override
String toString() {
  return 'CommandDto.setListSort(list: $list, sort: $sort)';
}


}

/// @nodoc
abstract mixin class $CommandDto_SetListSortCopyWith<$Res> implements $CommandDtoCopyWith<$Res> {
  factory $CommandDto_SetListSortCopyWith(CommandDto_SetListSort value, $Res Function(CommandDto_SetListSort) _then) = _$CommandDto_SetListSortCopyWithImpl;
@useResult
$Res call({
 ListKeyDto list, SortModeDto sort
});


$ListKeyDtoCopyWith<$Res> get list;

}
/// @nodoc
class _$CommandDto_SetListSortCopyWithImpl<$Res>
    implements $CommandDto_SetListSortCopyWith<$Res> {
  _$CommandDto_SetListSortCopyWithImpl(this._self, this._then);

  final CommandDto_SetListSort _self;
  final $Res Function(CommandDto_SetListSort) _then;

/// Create a copy of CommandDto
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? list = null,Object? sort = null,}) {
  return _then(CommandDto_SetListSort(
list: null == list ? _self.list : list // ignore: cast_nullable_to_non_nullable
as ListKeyDto,sort: null == sort ? _self.sort : sort // ignore: cast_nullable_to_non_nullable
as SortModeDto,
  ));
}

/// Create a copy of CommandDto
/// with the given fields replaced by the non-null parameter values.
@override
@pragma('vm:prefer-inline')
$ListKeyDtoCopyWith<$Res> get list {
  
  return $ListKeyDtoCopyWith<$Res>(_self.list, (value) {
    return _then(_self.copyWith(list: value));
  });
}
}

/// @nodoc


class CommandDto_RenameTag extends CommandDto {
  const CommandDto_RenameTag({required this.tag, required this.name, required this.merge}): super._();
  

 final  String tag;
 final  String name;
 final  bool merge;

/// Create a copy of CommandDto
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$CommandDto_RenameTagCopyWith<CommandDto_RenameTag> get copyWith => _$CommandDto_RenameTagCopyWithImpl<CommandDto_RenameTag>(this, _$identity);



@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is CommandDto_RenameTag&&(identical(other.tag, tag) || other.tag == tag)&&(identical(other.name, name) || other.name == name)&&(identical(other.merge, merge) || other.merge == merge));
}


@override
int get hashCode => Object.hash(runtimeType,tag,name,merge);

@override
String toString() {
  return 'CommandDto.renameTag(tag: $tag, name: $name, merge: $merge)';
}


}

/// @nodoc
abstract mixin class $CommandDto_RenameTagCopyWith<$Res> implements $CommandDtoCopyWith<$Res> {
  factory $CommandDto_RenameTagCopyWith(CommandDto_RenameTag value, $Res Function(CommandDto_RenameTag) _then) = _$CommandDto_RenameTagCopyWithImpl;
@useResult
$Res call({
 String tag, String name, bool merge
});




}
/// @nodoc
class _$CommandDto_RenameTagCopyWithImpl<$Res>
    implements $CommandDto_RenameTagCopyWith<$Res> {
  _$CommandDto_RenameTagCopyWithImpl(this._self, this._then);

  final CommandDto_RenameTag _self;
  final $Res Function(CommandDto_RenameTag) _then;

/// Create a copy of CommandDto
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? tag = null,Object? name = null,Object? merge = null,}) {
  return _then(CommandDto_RenameTag(
tag: null == tag ? _self.tag : tag // ignore: cast_nullable_to_non_nullable
as String,name: null == name ? _self.name : name // ignore: cast_nullable_to_non_nullable
as String,merge: null == merge ? _self.merge : merge // ignore: cast_nullable_to_non_nullable
as bool,
  ));
}


}

/// @nodoc


class CommandDto_DeleteTag extends CommandDto {
  const CommandDto_DeleteTag({required this.tag}): super._();
  

 final  String tag;

/// Create a copy of CommandDto
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$CommandDto_DeleteTagCopyWith<CommandDto_DeleteTag> get copyWith => _$CommandDto_DeleteTagCopyWithImpl<CommandDto_DeleteTag>(this, _$identity);



@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is CommandDto_DeleteTag&&(identical(other.tag, tag) || other.tag == tag));
}


@override
int get hashCode => Object.hash(runtimeType,tag);

@override
String toString() {
  return 'CommandDto.deleteTag(tag: $tag)';
}


}

/// @nodoc
abstract mixin class $CommandDto_DeleteTagCopyWith<$Res> implements $CommandDtoCopyWith<$Res> {
  factory $CommandDto_DeleteTagCopyWith(CommandDto_DeleteTag value, $Res Function(CommandDto_DeleteTag) _then) = _$CommandDto_DeleteTagCopyWithImpl;
@useResult
$Res call({
 String tag
});




}
/// @nodoc
class _$CommandDto_DeleteTagCopyWithImpl<$Res>
    implements $CommandDto_DeleteTagCopyWith<$Res> {
  _$CommandDto_DeleteTagCopyWithImpl(this._self, this._then);

  final CommandDto_DeleteTag _self;
  final $Res Function(CommandDto_DeleteTag) _then;

/// Create a copy of CommandDto
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? tag = null,}) {
  return _then(CommandDto_DeleteTag(
tag: null == tag ? _self.tag : tag // ignore: cast_nullable_to_non_nullable
as String,
  ));
}


}

/// @nodoc


class CommandDto_SetStarredSort extends CommandDto {
  const CommandDto_SetStarredSort({required this.sort}): super._();
  

 final  SortModeDto sort;

/// Create a copy of CommandDto
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$CommandDto_SetStarredSortCopyWith<CommandDto_SetStarredSort> get copyWith => _$CommandDto_SetStarredSortCopyWithImpl<CommandDto_SetStarredSort>(this, _$identity);



@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is CommandDto_SetStarredSort&&(identical(other.sort, sort) || other.sort == sort));
}


@override
int get hashCode => Object.hash(runtimeType,sort);

@override
String toString() {
  return 'CommandDto.setStarredSort(sort: $sort)';
}


}

/// @nodoc
abstract mixin class $CommandDto_SetStarredSortCopyWith<$Res> implements $CommandDtoCopyWith<$Res> {
  factory $CommandDto_SetStarredSortCopyWith(CommandDto_SetStarredSort value, $Res Function(CommandDto_SetStarredSort) _then) = _$CommandDto_SetStarredSortCopyWithImpl;
@useResult
$Res call({
 SortModeDto sort
});




}
/// @nodoc
class _$CommandDto_SetStarredSortCopyWithImpl<$Res>
    implements $CommandDto_SetStarredSortCopyWith<$Res> {
  _$CommandDto_SetStarredSortCopyWithImpl(this._self, this._then);

  final CommandDto_SetStarredSort _self;
  final $Res Function(CommandDto_SetStarredSort) _then;

/// Create a copy of CommandDto
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? sort = null,}) {
  return _then(CommandDto_SetStarredSort(
sort: null == sort ? _self.sort : sort // ignore: cast_nullable_to_non_nullable
as SortModeDto,
  ));
}


}

/// @nodoc


class CommandDto_AddTask extends CommandDto {
  const CommandDto_AddTask(this.field0): super._();
  

 final  NewTaskDto field0;

/// Create a copy of CommandDto
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$CommandDto_AddTaskCopyWith<CommandDto_AddTask> get copyWith => _$CommandDto_AddTaskCopyWithImpl<CommandDto_AddTask>(this, _$identity);



@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is CommandDto_AddTask&&(identical(other.field0, field0) || other.field0 == field0));
}


@override
int get hashCode => Object.hash(runtimeType,field0);

@override
String toString() {
  return 'CommandDto.addTask(field0: $field0)';
}


}

/// @nodoc
abstract mixin class $CommandDto_AddTaskCopyWith<$Res> implements $CommandDtoCopyWith<$Res> {
  factory $CommandDto_AddTaskCopyWith(CommandDto_AddTask value, $Res Function(CommandDto_AddTask) _then) = _$CommandDto_AddTaskCopyWithImpl;
@useResult
$Res call({
 NewTaskDto field0
});




}
/// @nodoc
class _$CommandDto_AddTaskCopyWithImpl<$Res>
    implements $CommandDto_AddTaskCopyWith<$Res> {
  _$CommandDto_AddTaskCopyWithImpl(this._self, this._then);

  final CommandDto_AddTask _self;
  final $Res Function(CommandDto_AddTask) _then;

/// Create a copy of CommandDto
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? field0 = null,}) {
  return _then(CommandDto_AddTask(
null == field0 ? _self.field0 : field0 // ignore: cast_nullable_to_non_nullable
as NewTaskDto,
  ));
}


}

/// @nodoc


class CommandDto_UpdateTask extends CommandDto {
  const CommandDto_UpdateTask({required this.id, required this.patch}): super._();
  

 final  String id;
 final  TaskPatchDto patch;

/// Create a copy of CommandDto
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$CommandDto_UpdateTaskCopyWith<CommandDto_UpdateTask> get copyWith => _$CommandDto_UpdateTaskCopyWithImpl<CommandDto_UpdateTask>(this, _$identity);



@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is CommandDto_UpdateTask&&(identical(other.id, id) || other.id == id)&&(identical(other.patch, patch) || other.patch == patch));
}


@override
int get hashCode => Object.hash(runtimeType,id,patch);

@override
String toString() {
  return 'CommandDto.updateTask(id: $id, patch: $patch)';
}


}

/// @nodoc
abstract mixin class $CommandDto_UpdateTaskCopyWith<$Res> implements $CommandDtoCopyWith<$Res> {
  factory $CommandDto_UpdateTaskCopyWith(CommandDto_UpdateTask value, $Res Function(CommandDto_UpdateTask) _then) = _$CommandDto_UpdateTaskCopyWithImpl;
@useResult
$Res call({
 String id, TaskPatchDto patch
});




}
/// @nodoc
class _$CommandDto_UpdateTaskCopyWithImpl<$Res>
    implements $CommandDto_UpdateTaskCopyWith<$Res> {
  _$CommandDto_UpdateTaskCopyWithImpl(this._self, this._then);

  final CommandDto_UpdateTask _self;
  final $Res Function(CommandDto_UpdateTask) _then;

/// Create a copy of CommandDto
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? id = null,Object? patch = null,}) {
  return _then(CommandDto_UpdateTask(
id: null == id ? _self.id : id // ignore: cast_nullable_to_non_nullable
as String,patch: null == patch ? _self.patch : patch // ignore: cast_nullable_to_non_nullable
as TaskPatchDto,
  ));
}


}

/// @nodoc


class CommandDto_MoveTask extends CommandDto {
  const CommandDto_MoveTask({required this.id, required this.to}): super._();
  

 final  String id;
 final  MoveToDto to;

/// Create a copy of CommandDto
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$CommandDto_MoveTaskCopyWith<CommandDto_MoveTask> get copyWith => _$CommandDto_MoveTaskCopyWithImpl<CommandDto_MoveTask>(this, _$identity);



@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is CommandDto_MoveTask&&(identical(other.id, id) || other.id == id)&&(identical(other.to, to) || other.to == to));
}


@override
int get hashCode => Object.hash(runtimeType,id,to);

@override
String toString() {
  return 'CommandDto.moveTask(id: $id, to: $to)';
}


}

/// @nodoc
abstract mixin class $CommandDto_MoveTaskCopyWith<$Res> implements $CommandDtoCopyWith<$Res> {
  factory $CommandDto_MoveTaskCopyWith(CommandDto_MoveTask value, $Res Function(CommandDto_MoveTask) _then) = _$CommandDto_MoveTaskCopyWithImpl;
@useResult
$Res call({
 String id, MoveToDto to
});




}
/// @nodoc
class _$CommandDto_MoveTaskCopyWithImpl<$Res>
    implements $CommandDto_MoveTaskCopyWith<$Res> {
  _$CommandDto_MoveTaskCopyWithImpl(this._self, this._then);

  final CommandDto_MoveTask _self;
  final $Res Function(CommandDto_MoveTask) _then;

/// Create a copy of CommandDto
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? id = null,Object? to = null,}) {
  return _then(CommandDto_MoveTask(
id: null == id ? _self.id : id // ignore: cast_nullable_to_non_nullable
as String,to: null == to ? _self.to : to // ignore: cast_nullable_to_non_nullable
as MoveToDto,
  ));
}


}

/// @nodoc


class CommandDto_Complete extends CommandDto {
  const CommandDto_Complete({required this.id}): super._();
  

 final  String id;

/// Create a copy of CommandDto
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$CommandDto_CompleteCopyWith<CommandDto_Complete> get copyWith => _$CommandDto_CompleteCopyWithImpl<CommandDto_Complete>(this, _$identity);



@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is CommandDto_Complete&&(identical(other.id, id) || other.id == id));
}


@override
int get hashCode => Object.hash(runtimeType,id);

@override
String toString() {
  return 'CommandDto.complete(id: $id)';
}


}

/// @nodoc
abstract mixin class $CommandDto_CompleteCopyWith<$Res> implements $CommandDtoCopyWith<$Res> {
  factory $CommandDto_CompleteCopyWith(CommandDto_Complete value, $Res Function(CommandDto_Complete) _then) = _$CommandDto_CompleteCopyWithImpl;
@useResult
$Res call({
 String id
});




}
/// @nodoc
class _$CommandDto_CompleteCopyWithImpl<$Res>
    implements $CommandDto_CompleteCopyWith<$Res> {
  _$CommandDto_CompleteCopyWithImpl(this._self, this._then);

  final CommandDto_Complete _self;
  final $Res Function(CommandDto_Complete) _then;

/// Create a copy of CommandDto
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? id = null,}) {
  return _then(CommandDto_Complete(
id: null == id ? _self.id : id // ignore: cast_nullable_to_non_nullable
as String,
  ));
}


}

/// @nodoc


class CommandDto_CompleteReminded extends CommandDto {
  const CommandDto_CompleteReminded({required this.id, required this.fireAt}): super._();
  

 final  String id;
 final  PlatformInt64 fireAt;

/// Create a copy of CommandDto
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$CommandDto_CompleteRemindedCopyWith<CommandDto_CompleteReminded> get copyWith => _$CommandDto_CompleteRemindedCopyWithImpl<CommandDto_CompleteReminded>(this, _$identity);



@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is CommandDto_CompleteReminded&&(identical(other.id, id) || other.id == id)&&(identical(other.fireAt, fireAt) || other.fireAt == fireAt));
}


@override
int get hashCode => Object.hash(runtimeType,id,fireAt);

@override
String toString() {
  return 'CommandDto.completeReminded(id: $id, fireAt: $fireAt)';
}


}

/// @nodoc
abstract mixin class $CommandDto_CompleteRemindedCopyWith<$Res> implements $CommandDtoCopyWith<$Res> {
  factory $CommandDto_CompleteRemindedCopyWith(CommandDto_CompleteReminded value, $Res Function(CommandDto_CompleteReminded) _then) = _$CommandDto_CompleteRemindedCopyWithImpl;
@useResult
$Res call({
 String id, PlatformInt64 fireAt
});




}
/// @nodoc
class _$CommandDto_CompleteRemindedCopyWithImpl<$Res>
    implements $CommandDto_CompleteRemindedCopyWith<$Res> {
  _$CommandDto_CompleteRemindedCopyWithImpl(this._self, this._then);

  final CommandDto_CompleteReminded _self;
  final $Res Function(CommandDto_CompleteReminded) _then;

/// Create a copy of CommandDto
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? id = null,Object? fireAt = null,}) {
  return _then(CommandDto_CompleteReminded(
id: null == id ? _self.id : id // ignore: cast_nullable_to_non_nullable
as String,fireAt: null == fireAt ? _self.fireAt : fireAt // ignore: cast_nullable_to_non_nullable
as PlatformInt64,
  ));
}


}

/// @nodoc


class CommandDto_Uncomplete extends CommandDto {
  const CommandDto_Uncomplete({required this.id}): super._();
  

 final  String id;

/// Create a copy of CommandDto
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$CommandDto_UncompleteCopyWith<CommandDto_Uncomplete> get copyWith => _$CommandDto_UncompleteCopyWithImpl<CommandDto_Uncomplete>(this, _$identity);



@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is CommandDto_Uncomplete&&(identical(other.id, id) || other.id == id));
}


@override
int get hashCode => Object.hash(runtimeType,id);

@override
String toString() {
  return 'CommandDto.uncomplete(id: $id)';
}


}

/// @nodoc
abstract mixin class $CommandDto_UncompleteCopyWith<$Res> implements $CommandDtoCopyWith<$Res> {
  factory $CommandDto_UncompleteCopyWith(CommandDto_Uncomplete value, $Res Function(CommandDto_Uncomplete) _then) = _$CommandDto_UncompleteCopyWithImpl;
@useResult
$Res call({
 String id
});




}
/// @nodoc
class _$CommandDto_UncompleteCopyWithImpl<$Res>
    implements $CommandDto_UncompleteCopyWith<$Res> {
  _$CommandDto_UncompleteCopyWithImpl(this._self, this._then);

  final CommandDto_Uncomplete _self;
  final $Res Function(CommandDto_Uncomplete) _then;

/// Create a copy of CommandDto
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? id = null,}) {
  return _then(CommandDto_Uncomplete(
id: null == id ? _self.id : id // ignore: cast_nullable_to_non_nullable
as String,
  ));
}


}

/// @nodoc


class CommandDto_DeleteTask extends CommandDto {
  const CommandDto_DeleteTask({required this.id}): super._();
  

 final  String id;

/// Create a copy of CommandDto
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$CommandDto_DeleteTaskCopyWith<CommandDto_DeleteTask> get copyWith => _$CommandDto_DeleteTaskCopyWithImpl<CommandDto_DeleteTask>(this, _$identity);



@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is CommandDto_DeleteTask&&(identical(other.id, id) || other.id == id));
}


@override
int get hashCode => Object.hash(runtimeType,id);

@override
String toString() {
  return 'CommandDto.deleteTask(id: $id)';
}


}

/// @nodoc
abstract mixin class $CommandDto_DeleteTaskCopyWith<$Res> implements $CommandDtoCopyWith<$Res> {
  factory $CommandDto_DeleteTaskCopyWith(CommandDto_DeleteTask value, $Res Function(CommandDto_DeleteTask) _then) = _$CommandDto_DeleteTaskCopyWithImpl;
@useResult
$Res call({
 String id
});




}
/// @nodoc
class _$CommandDto_DeleteTaskCopyWithImpl<$Res>
    implements $CommandDto_DeleteTaskCopyWith<$Res> {
  _$CommandDto_DeleteTaskCopyWithImpl(this._self, this._then);

  final CommandDto_DeleteTask _self;
  final $Res Function(CommandDto_DeleteTask) _then;

/// Create a copy of CommandDto
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? id = null,}) {
  return _then(CommandDto_DeleteTask(
id: null == id ? _self.id : id // ignore: cast_nullable_to_non_nullable
as String,
  ));
}


}

/// @nodoc


class CommandDto_DeleteCompleted extends CommandDto {
  const CommandDto_DeleteCompleted({required this.list}): super._();
  

 final  ListKeyDto list;

/// Create a copy of CommandDto
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$CommandDto_DeleteCompletedCopyWith<CommandDto_DeleteCompleted> get copyWith => _$CommandDto_DeleteCompletedCopyWithImpl<CommandDto_DeleteCompleted>(this, _$identity);



@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is CommandDto_DeleteCompleted&&(identical(other.list, list) || other.list == list));
}


@override
int get hashCode => Object.hash(runtimeType,list);

@override
String toString() {
  return 'CommandDto.deleteCompleted(list: $list)';
}


}

/// @nodoc
abstract mixin class $CommandDto_DeleteCompletedCopyWith<$Res> implements $CommandDtoCopyWith<$Res> {
  factory $CommandDto_DeleteCompletedCopyWith(CommandDto_DeleteCompleted value, $Res Function(CommandDto_DeleteCompleted) _then) = _$CommandDto_DeleteCompletedCopyWithImpl;
@useResult
$Res call({
 ListKeyDto list
});


$ListKeyDtoCopyWith<$Res> get list;

}
/// @nodoc
class _$CommandDto_DeleteCompletedCopyWithImpl<$Res>
    implements $CommandDto_DeleteCompletedCopyWith<$Res> {
  _$CommandDto_DeleteCompletedCopyWithImpl(this._self, this._then);

  final CommandDto_DeleteCompleted _self;
  final $Res Function(CommandDto_DeleteCompleted) _then;

/// Create a copy of CommandDto
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? list = null,}) {
  return _then(CommandDto_DeleteCompleted(
list: null == list ? _self.list : list // ignore: cast_nullable_to_non_nullable
as ListKeyDto,
  ));
}

/// Create a copy of CommandDto
/// with the given fields replaced by the non-null parameter values.
@override
@pragma('vm:prefer-inline')
$ListKeyDtoCopyWith<$Res> get list {
  
  return $ListKeyDtoCopyWith<$Res>(_self.list, (value) {
    return _then(_self.copyWith(list: value));
  });
}
}

/// @nodoc


class CommandDto_Undo extends CommandDto {
  const CommandDto_Undo(): super._();
  






@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is CommandDto_Undo);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
  return 'CommandDto.undo()';
}


}




/// @nodoc


class CommandDto_ImportGoogle extends CommandDto {
  const CommandDto_ImportGoogle({required this.json}): super._();
  

 final  String json;

/// Create a copy of CommandDto
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$CommandDto_ImportGoogleCopyWith<CommandDto_ImportGoogle> get copyWith => _$CommandDto_ImportGoogleCopyWithImpl<CommandDto_ImportGoogle>(this, _$identity);



@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is CommandDto_ImportGoogle&&(identical(other.json, json) || other.json == json));
}


@override
int get hashCode => Object.hash(runtimeType,json);

@override
String toString() {
  return 'CommandDto.importGoogle(json: $json)';
}


}

/// @nodoc
abstract mixin class $CommandDto_ImportGoogleCopyWith<$Res> implements $CommandDtoCopyWith<$Res> {
  factory $CommandDto_ImportGoogleCopyWith(CommandDto_ImportGoogle value, $Res Function(CommandDto_ImportGoogle) _then) = _$CommandDto_ImportGoogleCopyWithImpl;
@useResult
$Res call({
 String json
});




}
/// @nodoc
class _$CommandDto_ImportGoogleCopyWithImpl<$Res>
    implements $CommandDto_ImportGoogleCopyWith<$Res> {
  _$CommandDto_ImportGoogleCopyWithImpl(this._self, this._then);

  final CommandDto_ImportGoogle _self;
  final $Res Function(CommandDto_ImportGoogle) _then;

/// Create a copy of CommandDto
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? json = null,}) {
  return _then(CommandDto_ImportGoogle(
json: null == json ? _self.json : json // ignore: cast_nullable_to_non_nullable
as String,
  ));
}


}

/// @nodoc


class CommandDto_ExportJson extends CommandDto {
  const CommandDto_ExportJson(): super._();
  






@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is CommandDto_ExportJson);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
  return 'CommandDto.exportJson()';
}


}




/// @nodoc


class CommandDto_ExportTaskwarrior extends CommandDto {
  const CommandDto_ExportTaskwarrior(): super._();
  






@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is CommandDto_ExportTaskwarrior);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
  return 'CommandDto.exportTaskwarrior()';
}


}




/// @nodoc


class CommandDto_PreviewTaskwarriorImport extends CommandDto {
  const CommandDto_PreviewTaskwarriorImport({required this.json}): super._();
  

 final  String json;

/// Create a copy of CommandDto
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$CommandDto_PreviewTaskwarriorImportCopyWith<CommandDto_PreviewTaskwarriorImport> get copyWith => _$CommandDto_PreviewTaskwarriorImportCopyWithImpl<CommandDto_PreviewTaskwarriorImport>(this, _$identity);



@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is CommandDto_PreviewTaskwarriorImport&&(identical(other.json, json) || other.json == json));
}


@override
int get hashCode => Object.hash(runtimeType,json);

@override
String toString() {
  return 'CommandDto.previewTaskwarriorImport(json: $json)';
}


}

/// @nodoc
abstract mixin class $CommandDto_PreviewTaskwarriorImportCopyWith<$Res> implements $CommandDtoCopyWith<$Res> {
  factory $CommandDto_PreviewTaskwarriorImportCopyWith(CommandDto_PreviewTaskwarriorImport value, $Res Function(CommandDto_PreviewTaskwarriorImport) _then) = _$CommandDto_PreviewTaskwarriorImportCopyWithImpl;
@useResult
$Res call({
 String json
});




}
/// @nodoc
class _$CommandDto_PreviewTaskwarriorImportCopyWithImpl<$Res>
    implements $CommandDto_PreviewTaskwarriorImportCopyWith<$Res> {
  _$CommandDto_PreviewTaskwarriorImportCopyWithImpl(this._self, this._then);

  final CommandDto_PreviewTaskwarriorImport _self;
  final $Res Function(CommandDto_PreviewTaskwarriorImport) _then;

/// Create a copy of CommandDto
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? json = null,}) {
  return _then(CommandDto_PreviewTaskwarriorImport(
json: null == json ? _self.json : json // ignore: cast_nullable_to_non_nullable
as String,
  ));
}


}

/// @nodoc


class CommandDto_ImportTaskwarrior extends CommandDto {
  const CommandDto_ImportTaskwarrior({required this.json}): super._();
  

 final  String json;

/// Create a copy of CommandDto
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$CommandDto_ImportTaskwarriorCopyWith<CommandDto_ImportTaskwarrior> get copyWith => _$CommandDto_ImportTaskwarriorCopyWithImpl<CommandDto_ImportTaskwarrior>(this, _$identity);



@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is CommandDto_ImportTaskwarrior&&(identical(other.json, json) || other.json == json));
}


@override
int get hashCode => Object.hash(runtimeType,json);

@override
String toString() {
  return 'CommandDto.importTaskwarrior(json: $json)';
}


}

/// @nodoc
abstract mixin class $CommandDto_ImportTaskwarriorCopyWith<$Res> implements $CommandDtoCopyWith<$Res> {
  factory $CommandDto_ImportTaskwarriorCopyWith(CommandDto_ImportTaskwarrior value, $Res Function(CommandDto_ImportTaskwarrior) _then) = _$CommandDto_ImportTaskwarriorCopyWithImpl;
@useResult
$Res call({
 String json
});




}
/// @nodoc
class _$CommandDto_ImportTaskwarriorCopyWithImpl<$Res>
    implements $CommandDto_ImportTaskwarriorCopyWith<$Res> {
  _$CommandDto_ImportTaskwarriorCopyWithImpl(this._self, this._then);

  final CommandDto_ImportTaskwarrior _self;
  final $Res Function(CommandDto_ImportTaskwarrior) _then;

/// Create a copy of CommandDto
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? json = null,}) {
  return _then(CommandDto_ImportTaskwarrior(
json: null == json ? _self.json : json // ignore: cast_nullable_to_non_nullable
as String,
  ));
}


}

/// @nodoc


class CommandDto_PreviewImport extends CommandDto {
  const CommandDto_PreviewImport({required this.source, required this.data, required this.completed}): super._();
  

 final  ImportSourceDto source;
 final  String data;
 final  bool completed;

/// Create a copy of CommandDto
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$CommandDto_PreviewImportCopyWith<CommandDto_PreviewImport> get copyWith => _$CommandDto_PreviewImportCopyWithImpl<CommandDto_PreviewImport>(this, _$identity);



@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is CommandDto_PreviewImport&&(identical(other.source, source) || other.source == source)&&(identical(other.data, data) || other.data == data)&&(identical(other.completed, completed) || other.completed == completed));
}


@override
int get hashCode => Object.hash(runtimeType,source,data,completed);

@override
String toString() {
  return 'CommandDto.previewImport(source: $source, data: $data, completed: $completed)';
}


}

/// @nodoc
abstract mixin class $CommandDto_PreviewImportCopyWith<$Res> implements $CommandDtoCopyWith<$Res> {
  factory $CommandDto_PreviewImportCopyWith(CommandDto_PreviewImport value, $Res Function(CommandDto_PreviewImport) _then) = _$CommandDto_PreviewImportCopyWithImpl;
@useResult
$Res call({
 ImportSourceDto source, String data, bool completed
});




}
/// @nodoc
class _$CommandDto_PreviewImportCopyWithImpl<$Res>
    implements $CommandDto_PreviewImportCopyWith<$Res> {
  _$CommandDto_PreviewImportCopyWithImpl(this._self, this._then);

  final CommandDto_PreviewImport _self;
  final $Res Function(CommandDto_PreviewImport) _then;

/// Create a copy of CommandDto
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? source = null,Object? data = null,Object? completed = null,}) {
  return _then(CommandDto_PreviewImport(
source: null == source ? _self.source : source // ignore: cast_nullable_to_non_nullable
as ImportSourceDto,data: null == data ? _self.data : data // ignore: cast_nullable_to_non_nullable
as String,completed: null == completed ? _self.completed : completed // ignore: cast_nullable_to_non_nullable
as bool,
  ));
}


}

/// @nodoc


class CommandDto_ImportTasks extends CommandDto {
  const CommandDto_ImportTasks({required this.source, required this.data, required this.completed}): super._();
  

 final  ImportSourceDto source;
 final  String data;
 final  bool completed;

/// Create a copy of CommandDto
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$CommandDto_ImportTasksCopyWith<CommandDto_ImportTasks> get copyWith => _$CommandDto_ImportTasksCopyWithImpl<CommandDto_ImportTasks>(this, _$identity);



@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is CommandDto_ImportTasks&&(identical(other.source, source) || other.source == source)&&(identical(other.data, data) || other.data == data)&&(identical(other.completed, completed) || other.completed == completed));
}


@override
int get hashCode => Object.hash(runtimeType,source,data,completed);

@override
String toString() {
  return 'CommandDto.importTasks(source: $source, data: $data, completed: $completed)';
}


}

/// @nodoc
abstract mixin class $CommandDto_ImportTasksCopyWith<$Res> implements $CommandDtoCopyWith<$Res> {
  factory $CommandDto_ImportTasksCopyWith(CommandDto_ImportTasks value, $Res Function(CommandDto_ImportTasks) _then) = _$CommandDto_ImportTasksCopyWithImpl;
@useResult
$Res call({
 ImportSourceDto source, String data, bool completed
});




}
/// @nodoc
class _$CommandDto_ImportTasksCopyWithImpl<$Res>
    implements $CommandDto_ImportTasksCopyWith<$Res> {
  _$CommandDto_ImportTasksCopyWithImpl(this._self, this._then);

  final CommandDto_ImportTasks _self;
  final $Res Function(CommandDto_ImportTasks) _then;

/// Create a copy of CommandDto
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? source = null,Object? data = null,Object? completed = null,}) {
  return _then(CommandDto_ImportTasks(
source: null == source ? _self.source : source // ignore: cast_nullable_to_non_nullable
as ImportSourceDto,data: null == data ? _self.data : data // ignore: cast_nullable_to_non_nullable
as String,completed: null == completed ? _self.completed : completed // ignore: cast_nullable_to_non_nullable
as bool,
  ));
}


}

/// @nodoc
mixin _$CommandOutputDto {





@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is CommandOutputDto);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
  return 'CommandOutputDto()';
}


}

/// @nodoc
class $CommandOutputDtoCopyWith<$Res>  {
$CommandOutputDtoCopyWith(CommandOutputDto _, $Res Function(CommandOutputDto) __);
}


/// Adds pattern-matching-related methods to [CommandOutputDto].
extension CommandOutputDtoPatterns on CommandOutputDto {
/// A variant of `map` that fallback to returning `orElse`.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case _:
///     return orElse();
/// }
/// ```

@optionalTypeArgs TResult maybeMap<TResult extends Object?>({TResult Function( CommandOutputDto_Done value)?  done,TResult Function( CommandOutputDto_List value)?  list,TResult Function( CommandOutputDto_Task value)?  task,TResult Function( CommandOutputDto_Successor value)?  successor,TResult Function( CommandOutputDto_Count value)?  count,TResult Function( CommandOutputDto_Undone value)?  undone,TResult Function( CommandOutputDto_Import value)?  import_,TResult Function( CommandOutputDto_Export value)?  export_,TResult Function( CommandOutputDto_TwPreview value)?  twPreview,TResult Function( CommandOutputDto_Imported value)?  imported,required TResult orElse(),}){
final _that = this;
switch (_that) {
case CommandOutputDto_Done() when done != null:
return done(_that);case CommandOutputDto_List() when list != null:
return list(_that);case CommandOutputDto_Task() when task != null:
return task(_that);case CommandOutputDto_Successor() when successor != null:
return successor(_that);case CommandOutputDto_Count() when count != null:
return count(_that);case CommandOutputDto_Undone() when undone != null:
return undone(_that);case CommandOutputDto_Import() when import_ != null:
return import_(_that);case CommandOutputDto_Export() when export_ != null:
return export_(_that);case CommandOutputDto_TwPreview() when twPreview != null:
return twPreview(_that);case CommandOutputDto_Imported() when imported != null:
return imported(_that);case _:
  return orElse();

}
}
/// A `switch`-like method, using callbacks.
///
/// Callbacks receives the raw object, upcasted.
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case final Subclass2 value:
///     return ...;
/// }
/// ```

@optionalTypeArgs TResult map<TResult extends Object?>({required TResult Function( CommandOutputDto_Done value)  done,required TResult Function( CommandOutputDto_List value)  list,required TResult Function( CommandOutputDto_Task value)  task,required TResult Function( CommandOutputDto_Successor value)  successor,required TResult Function( CommandOutputDto_Count value)  count,required TResult Function( CommandOutputDto_Undone value)  undone,required TResult Function( CommandOutputDto_Import value)  import_,required TResult Function( CommandOutputDto_Export value)  export_,required TResult Function( CommandOutputDto_TwPreview value)  twPreview,required TResult Function( CommandOutputDto_Imported value)  imported,}){
final _that = this;
switch (_that) {
case CommandOutputDto_Done():
return done(_that);case CommandOutputDto_List():
return list(_that);case CommandOutputDto_Task():
return task(_that);case CommandOutputDto_Successor():
return successor(_that);case CommandOutputDto_Count():
return count(_that);case CommandOutputDto_Undone():
return undone(_that);case CommandOutputDto_Import():
return import_(_that);case CommandOutputDto_Export():
return export_(_that);case CommandOutputDto_TwPreview():
return twPreview(_that);case CommandOutputDto_Imported():
return imported(_that);}
}
/// A variant of `map` that fallback to returning `null`.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case _:
///     return null;
/// }
/// ```

@optionalTypeArgs TResult? mapOrNull<TResult extends Object?>({TResult? Function( CommandOutputDto_Done value)?  done,TResult? Function( CommandOutputDto_List value)?  list,TResult? Function( CommandOutputDto_Task value)?  task,TResult? Function( CommandOutputDto_Successor value)?  successor,TResult? Function( CommandOutputDto_Count value)?  count,TResult? Function( CommandOutputDto_Undone value)?  undone,TResult? Function( CommandOutputDto_Import value)?  import_,TResult? Function( CommandOutputDto_Export value)?  export_,TResult? Function( CommandOutputDto_TwPreview value)?  twPreview,TResult? Function( CommandOutputDto_Imported value)?  imported,}){
final _that = this;
switch (_that) {
case CommandOutputDto_Done() when done != null:
return done(_that);case CommandOutputDto_List() when list != null:
return list(_that);case CommandOutputDto_Task() when task != null:
return task(_that);case CommandOutputDto_Successor() when successor != null:
return successor(_that);case CommandOutputDto_Count() when count != null:
return count(_that);case CommandOutputDto_Undone() when undone != null:
return undone(_that);case CommandOutputDto_Import() when import_ != null:
return import_(_that);case CommandOutputDto_Export() when export_ != null:
return export_(_that);case CommandOutputDto_TwPreview() when twPreview != null:
return twPreview(_that);case CommandOutputDto_Imported() when imported != null:
return imported(_that);case _:
  return null;

}
}
/// A variant of `when` that fallback to an `orElse` callback.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case _:
///     return orElse();
/// }
/// ```

@optionalTypeArgs TResult maybeWhen<TResult extends Object?>({TResult Function()?  done,TResult Function( ListKeyDto field0)?  list,TResult Function( String field0)?  task,TResult Function( String? field0)?  successor,TResult Function( int field0)?  count,TResult Function( bool field0)?  undone,TResult Function( ImportReportDto field0)?  import_,TResult Function( String field0)?  export_,TResult Function( TwImportPreviewDto field0)?  twPreview,TResult Function( ImportSummaryDto field0)?  imported,required TResult orElse(),}) {final _that = this;
switch (_that) {
case CommandOutputDto_Done() when done != null:
return done();case CommandOutputDto_List() when list != null:
return list(_that.field0);case CommandOutputDto_Task() when task != null:
return task(_that.field0);case CommandOutputDto_Successor() when successor != null:
return successor(_that.field0);case CommandOutputDto_Count() when count != null:
return count(_that.field0);case CommandOutputDto_Undone() when undone != null:
return undone(_that.field0);case CommandOutputDto_Import() when import_ != null:
return import_(_that.field0);case CommandOutputDto_Export() when export_ != null:
return export_(_that.field0);case CommandOutputDto_TwPreview() when twPreview != null:
return twPreview(_that.field0);case CommandOutputDto_Imported() when imported != null:
return imported(_that.field0);case _:
  return orElse();

}
}
/// A `switch`-like method, using callbacks.
///
/// As opposed to `map`, this offers destructuring.
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case Subclass2(:final field2):
///     return ...;
/// }
/// ```

@optionalTypeArgs TResult when<TResult extends Object?>({required TResult Function()  done,required TResult Function( ListKeyDto field0)  list,required TResult Function( String field0)  task,required TResult Function( String? field0)  successor,required TResult Function( int field0)  count,required TResult Function( bool field0)  undone,required TResult Function( ImportReportDto field0)  import_,required TResult Function( String field0)  export_,required TResult Function( TwImportPreviewDto field0)  twPreview,required TResult Function( ImportSummaryDto field0)  imported,}) {final _that = this;
switch (_that) {
case CommandOutputDto_Done():
return done();case CommandOutputDto_List():
return list(_that.field0);case CommandOutputDto_Task():
return task(_that.field0);case CommandOutputDto_Successor():
return successor(_that.field0);case CommandOutputDto_Count():
return count(_that.field0);case CommandOutputDto_Undone():
return undone(_that.field0);case CommandOutputDto_Import():
return import_(_that.field0);case CommandOutputDto_Export():
return export_(_that.field0);case CommandOutputDto_TwPreview():
return twPreview(_that.field0);case CommandOutputDto_Imported():
return imported(_that.field0);}
}
/// A variant of `when` that fallback to returning `null`
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case _:
///     return null;
/// }
/// ```

@optionalTypeArgs TResult? whenOrNull<TResult extends Object?>({TResult? Function()?  done,TResult? Function( ListKeyDto field0)?  list,TResult? Function( String field0)?  task,TResult? Function( String? field0)?  successor,TResult? Function( int field0)?  count,TResult? Function( bool field0)?  undone,TResult? Function( ImportReportDto field0)?  import_,TResult? Function( String field0)?  export_,TResult? Function( TwImportPreviewDto field0)?  twPreview,TResult? Function( ImportSummaryDto field0)?  imported,}) {final _that = this;
switch (_that) {
case CommandOutputDto_Done() when done != null:
return done();case CommandOutputDto_List() when list != null:
return list(_that.field0);case CommandOutputDto_Task() when task != null:
return task(_that.field0);case CommandOutputDto_Successor() when successor != null:
return successor(_that.field0);case CommandOutputDto_Count() when count != null:
return count(_that.field0);case CommandOutputDto_Undone() when undone != null:
return undone(_that.field0);case CommandOutputDto_Import() when import_ != null:
return import_(_that.field0);case CommandOutputDto_Export() when export_ != null:
return export_(_that.field0);case CommandOutputDto_TwPreview() when twPreview != null:
return twPreview(_that.field0);case CommandOutputDto_Imported() when imported != null:
return imported(_that.field0);case _:
  return null;

}
}

}

/// @nodoc


class CommandOutputDto_Done extends CommandOutputDto {
  const CommandOutputDto_Done(): super._();
  






@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is CommandOutputDto_Done);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
  return 'CommandOutputDto.done()';
}


}




/// @nodoc


class CommandOutputDto_List extends CommandOutputDto {
  const CommandOutputDto_List(this.field0): super._();
  

 final  ListKeyDto field0;

/// Create a copy of CommandOutputDto
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$CommandOutputDto_ListCopyWith<CommandOutputDto_List> get copyWith => _$CommandOutputDto_ListCopyWithImpl<CommandOutputDto_List>(this, _$identity);



@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is CommandOutputDto_List&&(identical(other.field0, field0) || other.field0 == field0));
}


@override
int get hashCode => Object.hash(runtimeType,field0);

@override
String toString() {
  return 'CommandOutputDto.list(field0: $field0)';
}


}

/// @nodoc
abstract mixin class $CommandOutputDto_ListCopyWith<$Res> implements $CommandOutputDtoCopyWith<$Res> {
  factory $CommandOutputDto_ListCopyWith(CommandOutputDto_List value, $Res Function(CommandOutputDto_List) _then) = _$CommandOutputDto_ListCopyWithImpl;
@useResult
$Res call({
 ListKeyDto field0
});


$ListKeyDtoCopyWith<$Res> get field0;

}
/// @nodoc
class _$CommandOutputDto_ListCopyWithImpl<$Res>
    implements $CommandOutputDto_ListCopyWith<$Res> {
  _$CommandOutputDto_ListCopyWithImpl(this._self, this._then);

  final CommandOutputDto_List _self;
  final $Res Function(CommandOutputDto_List) _then;

/// Create a copy of CommandOutputDto
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? field0 = null,}) {
  return _then(CommandOutputDto_List(
null == field0 ? _self.field0 : field0 // ignore: cast_nullable_to_non_nullable
as ListKeyDto,
  ));
}

/// Create a copy of CommandOutputDto
/// with the given fields replaced by the non-null parameter values.
@override
@pragma('vm:prefer-inline')
$ListKeyDtoCopyWith<$Res> get field0 {
  
  return $ListKeyDtoCopyWith<$Res>(_self.field0, (value) {
    return _then(_self.copyWith(field0: value));
  });
}
}

/// @nodoc


class CommandOutputDto_Task extends CommandOutputDto {
  const CommandOutputDto_Task(this.field0): super._();
  

 final  String field0;

/// Create a copy of CommandOutputDto
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$CommandOutputDto_TaskCopyWith<CommandOutputDto_Task> get copyWith => _$CommandOutputDto_TaskCopyWithImpl<CommandOutputDto_Task>(this, _$identity);



@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is CommandOutputDto_Task&&(identical(other.field0, field0) || other.field0 == field0));
}


@override
int get hashCode => Object.hash(runtimeType,field0);

@override
String toString() {
  return 'CommandOutputDto.task(field0: $field0)';
}


}

/// @nodoc
abstract mixin class $CommandOutputDto_TaskCopyWith<$Res> implements $CommandOutputDtoCopyWith<$Res> {
  factory $CommandOutputDto_TaskCopyWith(CommandOutputDto_Task value, $Res Function(CommandOutputDto_Task) _then) = _$CommandOutputDto_TaskCopyWithImpl;
@useResult
$Res call({
 String field0
});




}
/// @nodoc
class _$CommandOutputDto_TaskCopyWithImpl<$Res>
    implements $CommandOutputDto_TaskCopyWith<$Res> {
  _$CommandOutputDto_TaskCopyWithImpl(this._self, this._then);

  final CommandOutputDto_Task _self;
  final $Res Function(CommandOutputDto_Task) _then;

/// Create a copy of CommandOutputDto
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? field0 = null,}) {
  return _then(CommandOutputDto_Task(
null == field0 ? _self.field0 : field0 // ignore: cast_nullable_to_non_nullable
as String,
  ));
}


}

/// @nodoc


class CommandOutputDto_Successor extends CommandOutputDto {
  const CommandOutputDto_Successor([this.field0]): super._();
  

 final  String? field0;

/// Create a copy of CommandOutputDto
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$CommandOutputDto_SuccessorCopyWith<CommandOutputDto_Successor> get copyWith => _$CommandOutputDto_SuccessorCopyWithImpl<CommandOutputDto_Successor>(this, _$identity);



@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is CommandOutputDto_Successor&&(identical(other.field0, field0) || other.field0 == field0));
}


@override
int get hashCode => Object.hash(runtimeType,field0);

@override
String toString() {
  return 'CommandOutputDto.successor(field0: $field0)';
}


}

/// @nodoc
abstract mixin class $CommandOutputDto_SuccessorCopyWith<$Res> implements $CommandOutputDtoCopyWith<$Res> {
  factory $CommandOutputDto_SuccessorCopyWith(CommandOutputDto_Successor value, $Res Function(CommandOutputDto_Successor) _then) = _$CommandOutputDto_SuccessorCopyWithImpl;
@useResult
$Res call({
 String? field0
});




}
/// @nodoc
class _$CommandOutputDto_SuccessorCopyWithImpl<$Res>
    implements $CommandOutputDto_SuccessorCopyWith<$Res> {
  _$CommandOutputDto_SuccessorCopyWithImpl(this._self, this._then);

  final CommandOutputDto_Successor _self;
  final $Res Function(CommandOutputDto_Successor) _then;

/// Create a copy of CommandOutputDto
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? field0 = freezed,}) {
  return _then(CommandOutputDto_Successor(
freezed == field0 ? _self.field0 : field0 // ignore: cast_nullable_to_non_nullable
as String?,
  ));
}


}

/// @nodoc


class CommandOutputDto_Count extends CommandOutputDto {
  const CommandOutputDto_Count(this.field0): super._();
  

 final  int field0;

/// Create a copy of CommandOutputDto
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$CommandOutputDto_CountCopyWith<CommandOutputDto_Count> get copyWith => _$CommandOutputDto_CountCopyWithImpl<CommandOutputDto_Count>(this, _$identity);



@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is CommandOutputDto_Count&&(identical(other.field0, field0) || other.field0 == field0));
}


@override
int get hashCode => Object.hash(runtimeType,field0);

@override
String toString() {
  return 'CommandOutputDto.count(field0: $field0)';
}


}

/// @nodoc
abstract mixin class $CommandOutputDto_CountCopyWith<$Res> implements $CommandOutputDtoCopyWith<$Res> {
  factory $CommandOutputDto_CountCopyWith(CommandOutputDto_Count value, $Res Function(CommandOutputDto_Count) _then) = _$CommandOutputDto_CountCopyWithImpl;
@useResult
$Res call({
 int field0
});




}
/// @nodoc
class _$CommandOutputDto_CountCopyWithImpl<$Res>
    implements $CommandOutputDto_CountCopyWith<$Res> {
  _$CommandOutputDto_CountCopyWithImpl(this._self, this._then);

  final CommandOutputDto_Count _self;
  final $Res Function(CommandOutputDto_Count) _then;

/// Create a copy of CommandOutputDto
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? field0 = null,}) {
  return _then(CommandOutputDto_Count(
null == field0 ? _self.field0 : field0 // ignore: cast_nullable_to_non_nullable
as int,
  ));
}


}

/// @nodoc


class CommandOutputDto_Undone extends CommandOutputDto {
  const CommandOutputDto_Undone(this.field0): super._();
  

 final  bool field0;

/// Create a copy of CommandOutputDto
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$CommandOutputDto_UndoneCopyWith<CommandOutputDto_Undone> get copyWith => _$CommandOutputDto_UndoneCopyWithImpl<CommandOutputDto_Undone>(this, _$identity);



@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is CommandOutputDto_Undone&&(identical(other.field0, field0) || other.field0 == field0));
}


@override
int get hashCode => Object.hash(runtimeType,field0);

@override
String toString() {
  return 'CommandOutputDto.undone(field0: $field0)';
}


}

/// @nodoc
abstract mixin class $CommandOutputDto_UndoneCopyWith<$Res> implements $CommandOutputDtoCopyWith<$Res> {
  factory $CommandOutputDto_UndoneCopyWith(CommandOutputDto_Undone value, $Res Function(CommandOutputDto_Undone) _then) = _$CommandOutputDto_UndoneCopyWithImpl;
@useResult
$Res call({
 bool field0
});




}
/// @nodoc
class _$CommandOutputDto_UndoneCopyWithImpl<$Res>
    implements $CommandOutputDto_UndoneCopyWith<$Res> {
  _$CommandOutputDto_UndoneCopyWithImpl(this._self, this._then);

  final CommandOutputDto_Undone _self;
  final $Res Function(CommandOutputDto_Undone) _then;

/// Create a copy of CommandOutputDto
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? field0 = null,}) {
  return _then(CommandOutputDto_Undone(
null == field0 ? _self.field0 : field0 // ignore: cast_nullable_to_non_nullable
as bool,
  ));
}


}

/// @nodoc


class CommandOutputDto_Import extends CommandOutputDto {
  const CommandOutputDto_Import(this.field0): super._();
  

 final  ImportReportDto field0;

/// Create a copy of CommandOutputDto
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$CommandOutputDto_ImportCopyWith<CommandOutputDto_Import> get copyWith => _$CommandOutputDto_ImportCopyWithImpl<CommandOutputDto_Import>(this, _$identity);



@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is CommandOutputDto_Import&&(identical(other.field0, field0) || other.field0 == field0));
}


@override
int get hashCode => Object.hash(runtimeType,field0);

@override
String toString() {
  return 'CommandOutputDto.import_(field0: $field0)';
}


}

/// @nodoc
abstract mixin class $CommandOutputDto_ImportCopyWith<$Res> implements $CommandOutputDtoCopyWith<$Res> {
  factory $CommandOutputDto_ImportCopyWith(CommandOutputDto_Import value, $Res Function(CommandOutputDto_Import) _then) = _$CommandOutputDto_ImportCopyWithImpl;
@useResult
$Res call({
 ImportReportDto field0
});




}
/// @nodoc
class _$CommandOutputDto_ImportCopyWithImpl<$Res>
    implements $CommandOutputDto_ImportCopyWith<$Res> {
  _$CommandOutputDto_ImportCopyWithImpl(this._self, this._then);

  final CommandOutputDto_Import _self;
  final $Res Function(CommandOutputDto_Import) _then;

/// Create a copy of CommandOutputDto
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? field0 = null,}) {
  return _then(CommandOutputDto_Import(
null == field0 ? _self.field0 : field0 // ignore: cast_nullable_to_non_nullable
as ImportReportDto,
  ));
}


}

/// @nodoc


class CommandOutputDto_Export extends CommandOutputDto {
  const CommandOutputDto_Export(this.field0): super._();
  

 final  String field0;

/// Create a copy of CommandOutputDto
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$CommandOutputDto_ExportCopyWith<CommandOutputDto_Export> get copyWith => _$CommandOutputDto_ExportCopyWithImpl<CommandOutputDto_Export>(this, _$identity);



@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is CommandOutputDto_Export&&(identical(other.field0, field0) || other.field0 == field0));
}


@override
int get hashCode => Object.hash(runtimeType,field0);

@override
String toString() {
  return 'CommandOutputDto.export_(field0: $field0)';
}


}

/// @nodoc
abstract mixin class $CommandOutputDto_ExportCopyWith<$Res> implements $CommandOutputDtoCopyWith<$Res> {
  factory $CommandOutputDto_ExportCopyWith(CommandOutputDto_Export value, $Res Function(CommandOutputDto_Export) _then) = _$CommandOutputDto_ExportCopyWithImpl;
@useResult
$Res call({
 String field0
});




}
/// @nodoc
class _$CommandOutputDto_ExportCopyWithImpl<$Res>
    implements $CommandOutputDto_ExportCopyWith<$Res> {
  _$CommandOutputDto_ExportCopyWithImpl(this._self, this._then);

  final CommandOutputDto_Export _self;
  final $Res Function(CommandOutputDto_Export) _then;

/// Create a copy of CommandOutputDto
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? field0 = null,}) {
  return _then(CommandOutputDto_Export(
null == field0 ? _self.field0 : field0 // ignore: cast_nullable_to_non_nullable
as String,
  ));
}


}

/// @nodoc


class CommandOutputDto_TwPreview extends CommandOutputDto {
  const CommandOutputDto_TwPreview(this.field0): super._();
  

 final  TwImportPreviewDto field0;

/// Create a copy of CommandOutputDto
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$CommandOutputDto_TwPreviewCopyWith<CommandOutputDto_TwPreview> get copyWith => _$CommandOutputDto_TwPreviewCopyWithImpl<CommandOutputDto_TwPreview>(this, _$identity);



@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is CommandOutputDto_TwPreview&&(identical(other.field0, field0) || other.field0 == field0));
}


@override
int get hashCode => Object.hash(runtimeType,field0);

@override
String toString() {
  return 'CommandOutputDto.twPreview(field0: $field0)';
}


}

/// @nodoc
abstract mixin class $CommandOutputDto_TwPreviewCopyWith<$Res> implements $CommandOutputDtoCopyWith<$Res> {
  factory $CommandOutputDto_TwPreviewCopyWith(CommandOutputDto_TwPreview value, $Res Function(CommandOutputDto_TwPreview) _then) = _$CommandOutputDto_TwPreviewCopyWithImpl;
@useResult
$Res call({
 TwImportPreviewDto field0
});




}
/// @nodoc
class _$CommandOutputDto_TwPreviewCopyWithImpl<$Res>
    implements $CommandOutputDto_TwPreviewCopyWith<$Res> {
  _$CommandOutputDto_TwPreviewCopyWithImpl(this._self, this._then);

  final CommandOutputDto_TwPreview _self;
  final $Res Function(CommandOutputDto_TwPreview) _then;

/// Create a copy of CommandOutputDto
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? field0 = null,}) {
  return _then(CommandOutputDto_TwPreview(
null == field0 ? _self.field0 : field0 // ignore: cast_nullable_to_non_nullable
as TwImportPreviewDto,
  ));
}


}

/// @nodoc


class CommandOutputDto_Imported extends CommandOutputDto {
  const CommandOutputDto_Imported(this.field0): super._();
  

 final  ImportSummaryDto field0;

/// Create a copy of CommandOutputDto
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$CommandOutputDto_ImportedCopyWith<CommandOutputDto_Imported> get copyWith => _$CommandOutputDto_ImportedCopyWithImpl<CommandOutputDto_Imported>(this, _$identity);



@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is CommandOutputDto_Imported&&(identical(other.field0, field0) || other.field0 == field0));
}


@override
int get hashCode => Object.hash(runtimeType,field0);

@override
String toString() {
  return 'CommandOutputDto.imported(field0: $field0)';
}


}

/// @nodoc
abstract mixin class $CommandOutputDto_ImportedCopyWith<$Res> implements $CommandOutputDtoCopyWith<$Res> {
  factory $CommandOutputDto_ImportedCopyWith(CommandOutputDto_Imported value, $Res Function(CommandOutputDto_Imported) _then) = _$CommandOutputDto_ImportedCopyWithImpl;
@useResult
$Res call({
 ImportSummaryDto field0
});




}
/// @nodoc
class _$CommandOutputDto_ImportedCopyWithImpl<$Res>
    implements $CommandOutputDto_ImportedCopyWith<$Res> {
  _$CommandOutputDto_ImportedCopyWithImpl(this._self, this._then);

  final CommandOutputDto_Imported _self;
  final $Res Function(CommandOutputDto_Imported) _then;

/// Create a copy of CommandOutputDto
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? field0 = null,}) {
  return _then(CommandOutputDto_Imported(
null == field0 ? _self.field0 : field0 // ignore: cast_nullable_to_non_nullable
as ImportSummaryDto,
  ));
}


}

/// @nodoc
mixin _$CommittedDto {





@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is CommittedDto);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
  return 'CommittedDto()';
}


}

/// @nodoc
class $CommittedDtoCopyWith<$Res>  {
$CommittedDtoCopyWith(CommittedDto _, $Res Function(CommittedDto) __);
}


/// Adds pattern-matching-related methods to [CommittedDto].
extension CommittedDtoPatterns on CommittedDto {
/// A variant of `map` that fallback to returning `orElse`.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case _:
///     return orElse();
/// }
/// ```

@optionalTypeArgs TResult maybeMap<TResult extends Object?>({TResult Function( CommittedDto_Done value)?  done,TResult Function( CommittedDto_Dropped value)?  dropped,TResult Function( CommittedDto_Unknown value)?  unknown,required TResult orElse(),}){
final _that = this;
switch (_that) {
case CommittedDto_Done() when done != null:
return done(_that);case CommittedDto_Dropped() when dropped != null:
return dropped(_that);case CommittedDto_Unknown() when unknown != null:
return unknown(_that);case _:
  return orElse();

}
}
/// A `switch`-like method, using callbacks.
///
/// Callbacks receives the raw object, upcasted.
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case final Subclass2 value:
///     return ...;
/// }
/// ```

@optionalTypeArgs TResult map<TResult extends Object?>({required TResult Function( CommittedDto_Done value)  done,required TResult Function( CommittedDto_Dropped value)  dropped,required TResult Function( CommittedDto_Unknown value)  unknown,}){
final _that = this;
switch (_that) {
case CommittedDto_Done():
return done(_that);case CommittedDto_Dropped():
return dropped(_that);case CommittedDto_Unknown():
return unknown(_that);}
}
/// A variant of `map` that fallback to returning `null`.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case _:
///     return null;
/// }
/// ```

@optionalTypeArgs TResult? mapOrNull<TResult extends Object?>({TResult? Function( CommittedDto_Done value)?  done,TResult? Function( CommittedDto_Dropped value)?  dropped,TResult? Function( CommittedDto_Unknown value)?  unknown,}){
final _that = this;
switch (_that) {
case CommittedDto_Done() when done != null:
return done(_that);case CommittedDto_Dropped() when dropped != null:
return dropped(_that);case CommittedDto_Unknown() when unknown != null:
return unknown(_that);case _:
  return null;

}
}
/// A variant of `when` that fallback to an `orElse` callback.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case _:
///     return orElse();
/// }
/// ```

@optionalTypeArgs TResult maybeWhen<TResult extends Object?>({TResult Function( int keyFormat)?  done,TResult Function( BridgeError error)?  dropped,TResult Function( BridgeError error)?  unknown,required TResult orElse(),}) {final _that = this;
switch (_that) {
case CommittedDto_Done() when done != null:
return done(_that.keyFormat);case CommittedDto_Dropped() when dropped != null:
return dropped(_that.error);case CommittedDto_Unknown() when unknown != null:
return unknown(_that.error);case _:
  return orElse();

}
}
/// A `switch`-like method, using callbacks.
///
/// As opposed to `map`, this offers destructuring.
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case Subclass2(:final field2):
///     return ...;
/// }
/// ```

@optionalTypeArgs TResult when<TResult extends Object?>({required TResult Function( int keyFormat)  done,required TResult Function( BridgeError error)  dropped,required TResult Function( BridgeError error)  unknown,}) {final _that = this;
switch (_that) {
case CommittedDto_Done():
return done(_that.keyFormat);case CommittedDto_Dropped():
return dropped(_that.error);case CommittedDto_Unknown():
return unknown(_that.error);}
}
/// A variant of `when` that fallback to returning `null`
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case _:
///     return null;
/// }
/// ```

@optionalTypeArgs TResult? whenOrNull<TResult extends Object?>({TResult? Function( int keyFormat)?  done,TResult? Function( BridgeError error)?  dropped,TResult? Function( BridgeError error)?  unknown,}) {final _that = this;
switch (_that) {
case CommittedDto_Done() when done != null:
return done(_that.keyFormat);case CommittedDto_Dropped() when dropped != null:
return dropped(_that.error);case CommittedDto_Unknown() when unknown != null:
return unknown(_that.error);case _:
  return null;

}
}

}

/// @nodoc


class CommittedDto_Done extends CommittedDto {
  const CommittedDto_Done({required this.keyFormat}): super._();
  

 final  int keyFormat;

/// Create a copy of CommittedDto
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$CommittedDto_DoneCopyWith<CommittedDto_Done> get copyWith => _$CommittedDto_DoneCopyWithImpl<CommittedDto_Done>(this, _$identity);



@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is CommittedDto_Done&&(identical(other.keyFormat, keyFormat) || other.keyFormat == keyFormat));
}


@override
int get hashCode => Object.hash(runtimeType,keyFormat);

@override
String toString() {
  return 'CommittedDto.done(keyFormat: $keyFormat)';
}


}

/// @nodoc
abstract mixin class $CommittedDto_DoneCopyWith<$Res> implements $CommittedDtoCopyWith<$Res> {
  factory $CommittedDto_DoneCopyWith(CommittedDto_Done value, $Res Function(CommittedDto_Done) _then) = _$CommittedDto_DoneCopyWithImpl;
@useResult
$Res call({
 int keyFormat
});




}
/// @nodoc
class _$CommittedDto_DoneCopyWithImpl<$Res>
    implements $CommittedDto_DoneCopyWith<$Res> {
  _$CommittedDto_DoneCopyWithImpl(this._self, this._then);

  final CommittedDto_Done _self;
  final $Res Function(CommittedDto_Done) _then;

/// Create a copy of CommittedDto
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? keyFormat = null,}) {
  return _then(CommittedDto_Done(
keyFormat: null == keyFormat ? _self.keyFormat : keyFormat // ignore: cast_nullable_to_non_nullable
as int,
  ));
}


}

/// @nodoc


class CommittedDto_Dropped extends CommittedDto {
  const CommittedDto_Dropped({required this.error}): super._();
  

 final  BridgeError error;

/// Create a copy of CommittedDto
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$CommittedDto_DroppedCopyWith<CommittedDto_Dropped> get copyWith => _$CommittedDto_DroppedCopyWithImpl<CommittedDto_Dropped>(this, _$identity);



@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is CommittedDto_Dropped&&(identical(other.error, error) || other.error == error));
}


@override
int get hashCode => Object.hash(runtimeType,error);

@override
String toString() {
  return 'CommittedDto.dropped(error: $error)';
}


}

/// @nodoc
abstract mixin class $CommittedDto_DroppedCopyWith<$Res> implements $CommittedDtoCopyWith<$Res> {
  factory $CommittedDto_DroppedCopyWith(CommittedDto_Dropped value, $Res Function(CommittedDto_Dropped) _then) = _$CommittedDto_DroppedCopyWithImpl;
@useResult
$Res call({
 BridgeError error
});




}
/// @nodoc
class _$CommittedDto_DroppedCopyWithImpl<$Res>
    implements $CommittedDto_DroppedCopyWith<$Res> {
  _$CommittedDto_DroppedCopyWithImpl(this._self, this._then);

  final CommittedDto_Dropped _self;
  final $Res Function(CommittedDto_Dropped) _then;

/// Create a copy of CommittedDto
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? error = null,}) {
  return _then(CommittedDto_Dropped(
error: null == error ? _self.error : error // ignore: cast_nullable_to_non_nullable
as BridgeError,
  ));
}


}

/// @nodoc


class CommittedDto_Unknown extends CommittedDto {
  const CommittedDto_Unknown({required this.error}): super._();
  

 final  BridgeError error;

/// Create a copy of CommittedDto
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$CommittedDto_UnknownCopyWith<CommittedDto_Unknown> get copyWith => _$CommittedDto_UnknownCopyWithImpl<CommittedDto_Unknown>(this, _$identity);



@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is CommittedDto_Unknown&&(identical(other.error, error) || other.error == error));
}


@override
int get hashCode => Object.hash(runtimeType,error);

@override
String toString() {
  return 'CommittedDto.unknown(error: $error)';
}


}

/// @nodoc
abstract mixin class $CommittedDto_UnknownCopyWith<$Res> implements $CommittedDtoCopyWith<$Res> {
  factory $CommittedDto_UnknownCopyWith(CommittedDto_Unknown value, $Res Function(CommittedDto_Unknown) _then) = _$CommittedDto_UnknownCopyWithImpl;
@useResult
$Res call({
 BridgeError error
});




}
/// @nodoc
class _$CommittedDto_UnknownCopyWithImpl<$Res>
    implements $CommittedDto_UnknownCopyWith<$Res> {
  _$CommittedDto_UnknownCopyWithImpl(this._self, this._then);

  final CommittedDto_Unknown _self;
  final $Res Function(CommittedDto_Unknown) _then;

/// Create a copy of CommittedDto
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? error = null,}) {
  return _then(CommittedDto_Unknown(
error: null == error ? _self.error : error // ignore: cast_nullable_to_non_nullable
as BridgeError,
  ));
}


}

/// @nodoc
mixin _$HeadingDto {





@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is HeadingDto);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
  return 'HeadingDto()';
}


}

/// @nodoc
class $HeadingDtoCopyWith<$Res>  {
$HeadingDtoCopyWith(HeadingDto _, $Res Function(HeadingDto) __);
}


/// Adds pattern-matching-related methods to [HeadingDto].
extension HeadingDtoPatterns on HeadingDto {
/// A variant of `map` that fallback to returning `orElse`.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case _:
///     return orElse();
/// }
/// ```

@optionalTypeArgs TResult maybeMap<TResult extends Object?>({TResult Function( HeadingDto_Past value)?  past,TResult Function( HeadingDto_Today value)?  today,TResult Function( HeadingDto_Tomorrow value)?  tomorrow,TResult Function( HeadingDto_On value)?  on_,TResult Function( HeadingDto_NoDate value)?  noDate,TResult Function( HeadingDto_NoDeadline value)?  noDeadline,TResult Function( HeadingDto_Priority value)?  priority,required TResult orElse(),}){
final _that = this;
switch (_that) {
case HeadingDto_Past() when past != null:
return past(_that);case HeadingDto_Today() when today != null:
return today(_that);case HeadingDto_Tomorrow() when tomorrow != null:
return tomorrow(_that);case HeadingDto_On() when on_ != null:
return on_(_that);case HeadingDto_NoDate() when noDate != null:
return noDate(_that);case HeadingDto_NoDeadline() when noDeadline != null:
return noDeadline(_that);case HeadingDto_Priority() when priority != null:
return priority(_that);case _:
  return orElse();

}
}
/// A `switch`-like method, using callbacks.
///
/// Callbacks receives the raw object, upcasted.
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case final Subclass2 value:
///     return ...;
/// }
/// ```

@optionalTypeArgs TResult map<TResult extends Object?>({required TResult Function( HeadingDto_Past value)  past,required TResult Function( HeadingDto_Today value)  today,required TResult Function( HeadingDto_Tomorrow value)  tomorrow,required TResult Function( HeadingDto_On value)  on_,required TResult Function( HeadingDto_NoDate value)  noDate,required TResult Function( HeadingDto_NoDeadline value)  noDeadline,required TResult Function( HeadingDto_Priority value)  priority,}){
final _that = this;
switch (_that) {
case HeadingDto_Past():
return past(_that);case HeadingDto_Today():
return today(_that);case HeadingDto_Tomorrow():
return tomorrow(_that);case HeadingDto_On():
return on_(_that);case HeadingDto_NoDate():
return noDate(_that);case HeadingDto_NoDeadline():
return noDeadline(_that);case HeadingDto_Priority():
return priority(_that);}
}
/// A variant of `map` that fallback to returning `null`.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case _:
///     return null;
/// }
/// ```

@optionalTypeArgs TResult? mapOrNull<TResult extends Object?>({TResult? Function( HeadingDto_Past value)?  past,TResult? Function( HeadingDto_Today value)?  today,TResult? Function( HeadingDto_Tomorrow value)?  tomorrow,TResult? Function( HeadingDto_On value)?  on_,TResult? Function( HeadingDto_NoDate value)?  noDate,TResult? Function( HeadingDto_NoDeadline value)?  noDeadline,TResult? Function( HeadingDto_Priority value)?  priority,}){
final _that = this;
switch (_that) {
case HeadingDto_Past() when past != null:
return past(_that);case HeadingDto_Today() when today != null:
return today(_that);case HeadingDto_Tomorrow() when tomorrow != null:
return tomorrow(_that);case HeadingDto_On() when on_ != null:
return on_(_that);case HeadingDto_NoDate() when noDate != null:
return noDate(_that);case HeadingDto_NoDeadline() when noDeadline != null:
return noDeadline(_that);case HeadingDto_Priority() when priority != null:
return priority(_that);case _:
  return null;

}
}
/// A variant of `when` that fallback to an `orElse` callback.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case _:
///     return orElse();
/// }
/// ```

@optionalTypeArgs TResult maybeWhen<TResult extends Object?>({TResult Function()?  past,TResult Function()?  today,TResult Function()?  tomorrow,TResult Function( String field0)?  on_,TResult Function()?  noDate,TResult Function()?  noDeadline,TResult Function( String? field0)?  priority,required TResult orElse(),}) {final _that = this;
switch (_that) {
case HeadingDto_Past() when past != null:
return past();case HeadingDto_Today() when today != null:
return today();case HeadingDto_Tomorrow() when tomorrow != null:
return tomorrow();case HeadingDto_On() when on_ != null:
return on_(_that.field0);case HeadingDto_NoDate() when noDate != null:
return noDate();case HeadingDto_NoDeadline() when noDeadline != null:
return noDeadline();case HeadingDto_Priority() when priority != null:
return priority(_that.field0);case _:
  return orElse();

}
}
/// A `switch`-like method, using callbacks.
///
/// As opposed to `map`, this offers destructuring.
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case Subclass2(:final field2):
///     return ...;
/// }
/// ```

@optionalTypeArgs TResult when<TResult extends Object?>({required TResult Function()  past,required TResult Function()  today,required TResult Function()  tomorrow,required TResult Function( String field0)  on_,required TResult Function()  noDate,required TResult Function()  noDeadline,required TResult Function( String? field0)  priority,}) {final _that = this;
switch (_that) {
case HeadingDto_Past():
return past();case HeadingDto_Today():
return today();case HeadingDto_Tomorrow():
return tomorrow();case HeadingDto_On():
return on_(_that.field0);case HeadingDto_NoDate():
return noDate();case HeadingDto_NoDeadline():
return noDeadline();case HeadingDto_Priority():
return priority(_that.field0);}
}
/// A variant of `when` that fallback to returning `null`
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case _:
///     return null;
/// }
/// ```

@optionalTypeArgs TResult? whenOrNull<TResult extends Object?>({TResult? Function()?  past,TResult? Function()?  today,TResult? Function()?  tomorrow,TResult? Function( String field0)?  on_,TResult? Function()?  noDate,TResult? Function()?  noDeadline,TResult? Function( String? field0)?  priority,}) {final _that = this;
switch (_that) {
case HeadingDto_Past() when past != null:
return past();case HeadingDto_Today() when today != null:
return today();case HeadingDto_Tomorrow() when tomorrow != null:
return tomorrow();case HeadingDto_On() when on_ != null:
return on_(_that.field0);case HeadingDto_NoDate() when noDate != null:
return noDate();case HeadingDto_NoDeadline() when noDeadline != null:
return noDeadline();case HeadingDto_Priority() when priority != null:
return priority(_that.field0);case _:
  return null;

}
}

}

/// @nodoc


class HeadingDto_Past extends HeadingDto {
  const HeadingDto_Past(): super._();
  






@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is HeadingDto_Past);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
  return 'HeadingDto.past()';
}


}




/// @nodoc


class HeadingDto_Today extends HeadingDto {
  const HeadingDto_Today(): super._();
  






@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is HeadingDto_Today);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
  return 'HeadingDto.today()';
}


}




/// @nodoc


class HeadingDto_Tomorrow extends HeadingDto {
  const HeadingDto_Tomorrow(): super._();
  






@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is HeadingDto_Tomorrow);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
  return 'HeadingDto.tomorrow()';
}


}




/// @nodoc


class HeadingDto_On extends HeadingDto {
  const HeadingDto_On(this.field0): super._();
  

 final  String field0;

/// Create a copy of HeadingDto
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$HeadingDto_OnCopyWith<HeadingDto_On> get copyWith => _$HeadingDto_OnCopyWithImpl<HeadingDto_On>(this, _$identity);



@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is HeadingDto_On&&(identical(other.field0, field0) || other.field0 == field0));
}


@override
int get hashCode => Object.hash(runtimeType,field0);

@override
String toString() {
  return 'HeadingDto.on_(field0: $field0)';
}


}

/// @nodoc
abstract mixin class $HeadingDto_OnCopyWith<$Res> implements $HeadingDtoCopyWith<$Res> {
  factory $HeadingDto_OnCopyWith(HeadingDto_On value, $Res Function(HeadingDto_On) _then) = _$HeadingDto_OnCopyWithImpl;
@useResult
$Res call({
 String field0
});




}
/// @nodoc
class _$HeadingDto_OnCopyWithImpl<$Res>
    implements $HeadingDto_OnCopyWith<$Res> {
  _$HeadingDto_OnCopyWithImpl(this._self, this._then);

  final HeadingDto_On _self;
  final $Res Function(HeadingDto_On) _then;

/// Create a copy of HeadingDto
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? field0 = null,}) {
  return _then(HeadingDto_On(
null == field0 ? _self.field0 : field0 // ignore: cast_nullable_to_non_nullable
as String,
  ));
}


}

/// @nodoc


class HeadingDto_NoDate extends HeadingDto {
  const HeadingDto_NoDate(): super._();
  






@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is HeadingDto_NoDate);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
  return 'HeadingDto.noDate()';
}


}




/// @nodoc


class HeadingDto_NoDeadline extends HeadingDto {
  const HeadingDto_NoDeadline(): super._();
  






@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is HeadingDto_NoDeadline);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
  return 'HeadingDto.noDeadline()';
}


}




/// @nodoc


class HeadingDto_Priority extends HeadingDto {
  const HeadingDto_Priority([this.field0]): super._();
  

 final  String? field0;

/// Create a copy of HeadingDto
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$HeadingDto_PriorityCopyWith<HeadingDto_Priority> get copyWith => _$HeadingDto_PriorityCopyWithImpl<HeadingDto_Priority>(this, _$identity);



@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is HeadingDto_Priority&&(identical(other.field0, field0) || other.field0 == field0));
}


@override
int get hashCode => Object.hash(runtimeType,field0);

@override
String toString() {
  return 'HeadingDto.priority(field0: $field0)';
}


}

/// @nodoc
abstract mixin class $HeadingDto_PriorityCopyWith<$Res> implements $HeadingDtoCopyWith<$Res> {
  factory $HeadingDto_PriorityCopyWith(HeadingDto_Priority value, $Res Function(HeadingDto_Priority) _then) = _$HeadingDto_PriorityCopyWithImpl;
@useResult
$Res call({
 String? field0
});




}
/// @nodoc
class _$HeadingDto_PriorityCopyWithImpl<$Res>
    implements $HeadingDto_PriorityCopyWith<$Res> {
  _$HeadingDto_PriorityCopyWithImpl(this._self, this._then);

  final HeadingDto_Priority _self;
  final $Res Function(HeadingDto_Priority) _then;

/// Create a copy of HeadingDto
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? field0 = freezed,}) {
  return _then(HeadingDto_Priority(
freezed == field0 ? _self.field0 : field0 // ignore: cast_nullable_to_non_nullable
as String?,
  ));
}


}

/// @nodoc
mixin _$LinkStateDto {





@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is LinkStateDto);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
  return 'LinkStateDto()';
}


}

/// @nodoc
class $LinkStateDtoCopyWith<$Res>  {
$LinkStateDtoCopyWith(LinkStateDto _, $Res Function(LinkStateDto) __);
}


/// Adds pattern-matching-related methods to [LinkStateDto].
extension LinkStateDtoPatterns on LinkStateDto {
/// A variant of `map` that fallback to returning `orElse`.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case _:
///     return orElse();
/// }
/// ```

@optionalTypeArgs TResult maybeMap<TResult extends Object?>({TResult Function( LinkStateDto_Open value)?  open,TResult Function( LinkStateDto_Asks value)?  asks,TResult Function( LinkStateDto_Linking value)?  linking,TResult Function( LinkStateDto_Linked value)?  linked,required TResult orElse(),}){
final _that = this;
switch (_that) {
case LinkStateDto_Open() when open != null:
return open(_that);case LinkStateDto_Asks() when asks != null:
return asks(_that);case LinkStateDto_Linking() when linking != null:
return linking(_that);case LinkStateDto_Linked() when linked != null:
return linked(_that);case _:
  return orElse();

}
}
/// A `switch`-like method, using callbacks.
///
/// Callbacks receives the raw object, upcasted.
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case final Subclass2 value:
///     return ...;
/// }
/// ```

@optionalTypeArgs TResult map<TResult extends Object?>({required TResult Function( LinkStateDto_Open value)  open,required TResult Function( LinkStateDto_Asks value)  asks,required TResult Function( LinkStateDto_Linking value)  linking,required TResult Function( LinkStateDto_Linked value)  linked,}){
final _that = this;
switch (_that) {
case LinkStateDto_Open():
return open(_that);case LinkStateDto_Asks():
return asks(_that);case LinkStateDto_Linking():
return linking(_that);case LinkStateDto_Linked():
return linked(_that);}
}
/// A variant of `map` that fallback to returning `null`.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case _:
///     return null;
/// }
/// ```

@optionalTypeArgs TResult? mapOrNull<TResult extends Object?>({TResult? Function( LinkStateDto_Open value)?  open,TResult? Function( LinkStateDto_Asks value)?  asks,TResult? Function( LinkStateDto_Linking value)?  linking,TResult? Function( LinkStateDto_Linked value)?  linked,}){
final _that = this;
switch (_that) {
case LinkStateDto_Open() when open != null:
return open(_that);case LinkStateDto_Asks() when asks != null:
return asks(_that);case LinkStateDto_Linking() when linking != null:
return linking(_that);case LinkStateDto_Linked() when linked != null:
return linked(_that);case _:
  return null;

}
}
/// A variant of `when` that fallback to an `orElse` callback.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case _:
///     return orElse();
/// }
/// ```

@optionalTypeArgs TResult maybeWhen<TResult extends Object?>({TResult Function()?  open,TResult Function( String deviceName,  Uint8List numbers)?  asks,TResult Function()?  linking,TResult Function()?  linked,required TResult orElse(),}) {final _that = this;
switch (_that) {
case LinkStateDto_Open() when open != null:
return open();case LinkStateDto_Asks() when asks != null:
return asks(_that.deviceName,_that.numbers);case LinkStateDto_Linking() when linking != null:
return linking();case LinkStateDto_Linked() when linked != null:
return linked();case _:
  return orElse();

}
}
/// A `switch`-like method, using callbacks.
///
/// As opposed to `map`, this offers destructuring.
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case Subclass2(:final field2):
///     return ...;
/// }
/// ```

@optionalTypeArgs TResult when<TResult extends Object?>({required TResult Function()  open,required TResult Function( String deviceName,  Uint8List numbers)  asks,required TResult Function()  linking,required TResult Function()  linked,}) {final _that = this;
switch (_that) {
case LinkStateDto_Open():
return open();case LinkStateDto_Asks():
return asks(_that.deviceName,_that.numbers);case LinkStateDto_Linking():
return linking();case LinkStateDto_Linked():
return linked();}
}
/// A variant of `when` that fallback to returning `null`
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case _:
///     return null;
/// }
/// ```

@optionalTypeArgs TResult? whenOrNull<TResult extends Object?>({TResult? Function()?  open,TResult? Function( String deviceName,  Uint8List numbers)?  asks,TResult? Function()?  linking,TResult? Function()?  linked,}) {final _that = this;
switch (_that) {
case LinkStateDto_Open() when open != null:
return open();case LinkStateDto_Asks() when asks != null:
return asks(_that.deviceName,_that.numbers);case LinkStateDto_Linking() when linking != null:
return linking();case LinkStateDto_Linked() when linked != null:
return linked();case _:
  return null;

}
}

}

/// @nodoc


class LinkStateDto_Open extends LinkStateDto {
  const LinkStateDto_Open(): super._();
  






@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is LinkStateDto_Open);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
  return 'LinkStateDto.open()';
}


}




/// @nodoc


class LinkStateDto_Asks extends LinkStateDto {
  const LinkStateDto_Asks({required this.deviceName, required this.numbers}): super._();
  

 final  String deviceName;
 final  Uint8List numbers;

/// Create a copy of LinkStateDto
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$LinkStateDto_AsksCopyWith<LinkStateDto_Asks> get copyWith => _$LinkStateDto_AsksCopyWithImpl<LinkStateDto_Asks>(this, _$identity);



@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is LinkStateDto_Asks&&(identical(other.deviceName, deviceName) || other.deviceName == deviceName)&&const DeepCollectionEquality().equals(other.numbers, numbers));
}


@override
int get hashCode => Object.hash(runtimeType,deviceName,const DeepCollectionEquality().hash(numbers));

@override
String toString() {
  return 'LinkStateDto.asks(deviceName: $deviceName, numbers: $numbers)';
}


}

/// @nodoc
abstract mixin class $LinkStateDto_AsksCopyWith<$Res> implements $LinkStateDtoCopyWith<$Res> {
  factory $LinkStateDto_AsksCopyWith(LinkStateDto_Asks value, $Res Function(LinkStateDto_Asks) _then) = _$LinkStateDto_AsksCopyWithImpl;
@useResult
$Res call({
 String deviceName, Uint8List numbers
});




}
/// @nodoc
class _$LinkStateDto_AsksCopyWithImpl<$Res>
    implements $LinkStateDto_AsksCopyWith<$Res> {
  _$LinkStateDto_AsksCopyWithImpl(this._self, this._then);

  final LinkStateDto_Asks _self;
  final $Res Function(LinkStateDto_Asks) _then;

/// Create a copy of LinkStateDto
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? deviceName = null,Object? numbers = null,}) {
  return _then(LinkStateDto_Asks(
deviceName: null == deviceName ? _self.deviceName : deviceName // ignore: cast_nullable_to_non_nullable
as String,numbers: null == numbers ? _self.numbers : numbers // ignore: cast_nullable_to_non_nullable
as Uint8List,
  ));
}


}

/// @nodoc


class LinkStateDto_Linking extends LinkStateDto {
  const LinkStateDto_Linking(): super._();
  






@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is LinkStateDto_Linking);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
  return 'LinkStateDto.linking()';
}


}




/// @nodoc


class LinkStateDto_Linked extends LinkStateDto {
  const LinkStateDto_Linked(): super._();
  






@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is LinkStateDto_Linked);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
  return 'LinkStateDto.linked()';
}


}




/// @nodoc
mixin _$ListKeyDto {





@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is ListKeyDto);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
  return 'ListKeyDto()';
}


}

/// @nodoc
class $ListKeyDtoCopyWith<$Res>  {
$ListKeyDtoCopyWith(ListKeyDto _, $Res Function(ListKeyDto) __);
}


/// Adds pattern-matching-related methods to [ListKeyDto].
extension ListKeyDtoPatterns on ListKeyDto {
/// A variant of `map` that fallback to returning `orElse`.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case _:
///     return orElse();
/// }
/// ```

@optionalTypeArgs TResult maybeMap<TResult extends Object?>({TResult Function( ListKeyDto_MyTasks value)?  myTasks,TResult Function( ListKeyDto_Named value)?  named,required TResult orElse(),}){
final _that = this;
switch (_that) {
case ListKeyDto_MyTasks() when myTasks != null:
return myTasks(_that);case ListKeyDto_Named() when named != null:
return named(_that);case _:
  return orElse();

}
}
/// A `switch`-like method, using callbacks.
///
/// Callbacks receives the raw object, upcasted.
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case final Subclass2 value:
///     return ...;
/// }
/// ```

@optionalTypeArgs TResult map<TResult extends Object?>({required TResult Function( ListKeyDto_MyTasks value)  myTasks,required TResult Function( ListKeyDto_Named value)  named,}){
final _that = this;
switch (_that) {
case ListKeyDto_MyTasks():
return myTasks(_that);case ListKeyDto_Named():
return named(_that);}
}
/// A variant of `map` that fallback to returning `null`.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case _:
///     return null;
/// }
/// ```

@optionalTypeArgs TResult? mapOrNull<TResult extends Object?>({TResult? Function( ListKeyDto_MyTasks value)?  myTasks,TResult? Function( ListKeyDto_Named value)?  named,}){
final _that = this;
switch (_that) {
case ListKeyDto_MyTasks() when myTasks != null:
return myTasks(_that);case ListKeyDto_Named() when named != null:
return named(_that);case _:
  return null;

}
}
/// A variant of `when` that fallback to an `orElse` callback.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case _:
///     return orElse();
/// }
/// ```

@optionalTypeArgs TResult maybeWhen<TResult extends Object?>({TResult Function()?  myTasks,TResult Function( String field0)?  named,required TResult orElse(),}) {final _that = this;
switch (_that) {
case ListKeyDto_MyTasks() when myTasks != null:
return myTasks();case ListKeyDto_Named() when named != null:
return named(_that.field0);case _:
  return orElse();

}
}
/// A `switch`-like method, using callbacks.
///
/// As opposed to `map`, this offers destructuring.
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case Subclass2(:final field2):
///     return ...;
/// }
/// ```

@optionalTypeArgs TResult when<TResult extends Object?>({required TResult Function()  myTasks,required TResult Function( String field0)  named,}) {final _that = this;
switch (_that) {
case ListKeyDto_MyTasks():
return myTasks();case ListKeyDto_Named():
return named(_that.field0);}
}
/// A variant of `when` that fallback to returning `null`
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case _:
///     return null;
/// }
/// ```

@optionalTypeArgs TResult? whenOrNull<TResult extends Object?>({TResult? Function()?  myTasks,TResult? Function( String field0)?  named,}) {final _that = this;
switch (_that) {
case ListKeyDto_MyTasks() when myTasks != null:
return myTasks();case ListKeyDto_Named() when named != null:
return named(_that.field0);case _:
  return null;

}
}

}

/// @nodoc


class ListKeyDto_MyTasks extends ListKeyDto {
  const ListKeyDto_MyTasks(): super._();
  






@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is ListKeyDto_MyTasks);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
  return 'ListKeyDto.myTasks()';
}


}




/// @nodoc


class ListKeyDto_Named extends ListKeyDto {
  const ListKeyDto_Named(this.field0): super._();
  

 final  String field0;

/// Create a copy of ListKeyDto
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$ListKeyDto_NamedCopyWith<ListKeyDto_Named> get copyWith => _$ListKeyDto_NamedCopyWithImpl<ListKeyDto_Named>(this, _$identity);



@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is ListKeyDto_Named&&(identical(other.field0, field0) || other.field0 == field0));
}


@override
int get hashCode => Object.hash(runtimeType,field0);

@override
String toString() {
  return 'ListKeyDto.named(field0: $field0)';
}


}

/// @nodoc
abstract mixin class $ListKeyDto_NamedCopyWith<$Res> implements $ListKeyDtoCopyWith<$Res> {
  factory $ListKeyDto_NamedCopyWith(ListKeyDto_Named value, $Res Function(ListKeyDto_Named) _then) = _$ListKeyDto_NamedCopyWithImpl;
@useResult
$Res call({
 String field0
});




}
/// @nodoc
class _$ListKeyDto_NamedCopyWithImpl<$Res>
    implements $ListKeyDto_NamedCopyWith<$Res> {
  _$ListKeyDto_NamedCopyWithImpl(this._self, this._then);

  final ListKeyDto_Named _self;
  final $Res Function(ListKeyDto_Named) _then;

/// Create a copy of ListKeyDto
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? field0 = null,}) {
  return _then(ListKeyDto_Named(
null == field0 ? _self.field0 : field0 // ignore: cast_nullable_to_non_nullable
as String,
  ));
}


}

/// @nodoc
mixin _$MonthlyByDto {





@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is MonthlyByDto);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
  return 'MonthlyByDto()';
}


}

/// @nodoc
class $MonthlyByDtoCopyWith<$Res>  {
$MonthlyByDtoCopyWith(MonthlyByDto _, $Res Function(MonthlyByDto) __);
}


/// Adds pattern-matching-related methods to [MonthlyByDto].
extension MonthlyByDtoPatterns on MonthlyByDto {
/// A variant of `map` that fallback to returning `orElse`.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case _:
///     return orElse();
/// }
/// ```

@optionalTypeArgs TResult maybeMap<TResult extends Object?>({TResult Function( MonthlyByDto_DayOfMonth value)?  dayOfMonth,TResult Function( MonthlyByDto_NthWeekday value)?  nthWeekday,required TResult orElse(),}){
final _that = this;
switch (_that) {
case MonthlyByDto_DayOfMonth() when dayOfMonth != null:
return dayOfMonth(_that);case MonthlyByDto_NthWeekday() when nthWeekday != null:
return nthWeekday(_that);case _:
  return orElse();

}
}
/// A `switch`-like method, using callbacks.
///
/// Callbacks receives the raw object, upcasted.
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case final Subclass2 value:
///     return ...;
/// }
/// ```

@optionalTypeArgs TResult map<TResult extends Object?>({required TResult Function( MonthlyByDto_DayOfMonth value)  dayOfMonth,required TResult Function( MonthlyByDto_NthWeekday value)  nthWeekday,}){
final _that = this;
switch (_that) {
case MonthlyByDto_DayOfMonth():
return dayOfMonth(_that);case MonthlyByDto_NthWeekday():
return nthWeekday(_that);}
}
/// A variant of `map` that fallback to returning `null`.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case _:
///     return null;
/// }
/// ```

@optionalTypeArgs TResult? mapOrNull<TResult extends Object?>({TResult? Function( MonthlyByDto_DayOfMonth value)?  dayOfMonth,TResult? Function( MonthlyByDto_NthWeekday value)?  nthWeekday,}){
final _that = this;
switch (_that) {
case MonthlyByDto_DayOfMonth() when dayOfMonth != null:
return dayOfMonth(_that);case MonthlyByDto_NthWeekday() when nthWeekday != null:
return nthWeekday(_that);case _:
  return null;

}
}
/// A variant of `when` that fallback to an `orElse` callback.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case _:
///     return orElse();
/// }
/// ```

@optionalTypeArgs TResult maybeWhen<TResult extends Object?>({TResult Function( int field0)?  dayOfMonth,TResult Function( int n,  WeekdayDto weekday)?  nthWeekday,required TResult orElse(),}) {final _that = this;
switch (_that) {
case MonthlyByDto_DayOfMonth() when dayOfMonth != null:
return dayOfMonth(_that.field0);case MonthlyByDto_NthWeekday() when nthWeekday != null:
return nthWeekday(_that.n,_that.weekday);case _:
  return orElse();

}
}
/// A `switch`-like method, using callbacks.
///
/// As opposed to `map`, this offers destructuring.
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case Subclass2(:final field2):
///     return ...;
/// }
/// ```

@optionalTypeArgs TResult when<TResult extends Object?>({required TResult Function( int field0)  dayOfMonth,required TResult Function( int n,  WeekdayDto weekday)  nthWeekday,}) {final _that = this;
switch (_that) {
case MonthlyByDto_DayOfMonth():
return dayOfMonth(_that.field0);case MonthlyByDto_NthWeekday():
return nthWeekday(_that.n,_that.weekday);}
}
/// A variant of `when` that fallback to returning `null`
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case _:
///     return null;
/// }
/// ```

@optionalTypeArgs TResult? whenOrNull<TResult extends Object?>({TResult? Function( int field0)?  dayOfMonth,TResult? Function( int n,  WeekdayDto weekday)?  nthWeekday,}) {final _that = this;
switch (_that) {
case MonthlyByDto_DayOfMonth() when dayOfMonth != null:
return dayOfMonth(_that.field0);case MonthlyByDto_NthWeekday() when nthWeekday != null:
return nthWeekday(_that.n,_that.weekday);case _:
  return null;

}
}

}

/// @nodoc


class MonthlyByDto_DayOfMonth extends MonthlyByDto {
  const MonthlyByDto_DayOfMonth(this.field0): super._();
  

 final  int field0;

/// Create a copy of MonthlyByDto
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$MonthlyByDto_DayOfMonthCopyWith<MonthlyByDto_DayOfMonth> get copyWith => _$MonthlyByDto_DayOfMonthCopyWithImpl<MonthlyByDto_DayOfMonth>(this, _$identity);



@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is MonthlyByDto_DayOfMonth&&(identical(other.field0, field0) || other.field0 == field0));
}


@override
int get hashCode => Object.hash(runtimeType,field0);

@override
String toString() {
  return 'MonthlyByDto.dayOfMonth(field0: $field0)';
}


}

/// @nodoc
abstract mixin class $MonthlyByDto_DayOfMonthCopyWith<$Res> implements $MonthlyByDtoCopyWith<$Res> {
  factory $MonthlyByDto_DayOfMonthCopyWith(MonthlyByDto_DayOfMonth value, $Res Function(MonthlyByDto_DayOfMonth) _then) = _$MonthlyByDto_DayOfMonthCopyWithImpl;
@useResult
$Res call({
 int field0
});




}
/// @nodoc
class _$MonthlyByDto_DayOfMonthCopyWithImpl<$Res>
    implements $MonthlyByDto_DayOfMonthCopyWith<$Res> {
  _$MonthlyByDto_DayOfMonthCopyWithImpl(this._self, this._then);

  final MonthlyByDto_DayOfMonth _self;
  final $Res Function(MonthlyByDto_DayOfMonth) _then;

/// Create a copy of MonthlyByDto
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? field0 = null,}) {
  return _then(MonthlyByDto_DayOfMonth(
null == field0 ? _self.field0 : field0 // ignore: cast_nullable_to_non_nullable
as int,
  ));
}


}

/// @nodoc


class MonthlyByDto_NthWeekday extends MonthlyByDto {
  const MonthlyByDto_NthWeekday({required this.n, required this.weekday}): super._();
  

 final  int n;
 final  WeekdayDto weekday;

/// Create a copy of MonthlyByDto
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$MonthlyByDto_NthWeekdayCopyWith<MonthlyByDto_NthWeekday> get copyWith => _$MonthlyByDto_NthWeekdayCopyWithImpl<MonthlyByDto_NthWeekday>(this, _$identity);



@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is MonthlyByDto_NthWeekday&&(identical(other.n, n) || other.n == n)&&(identical(other.weekday, weekday) || other.weekday == weekday));
}


@override
int get hashCode => Object.hash(runtimeType,n,weekday);

@override
String toString() {
  return 'MonthlyByDto.nthWeekday(n: $n, weekday: $weekday)';
}


}

/// @nodoc
abstract mixin class $MonthlyByDto_NthWeekdayCopyWith<$Res> implements $MonthlyByDtoCopyWith<$Res> {
  factory $MonthlyByDto_NthWeekdayCopyWith(MonthlyByDto_NthWeekday value, $Res Function(MonthlyByDto_NthWeekday) _then) = _$MonthlyByDto_NthWeekdayCopyWithImpl;
@useResult
$Res call({
 int n, WeekdayDto weekday
});




}
/// @nodoc
class _$MonthlyByDto_NthWeekdayCopyWithImpl<$Res>
    implements $MonthlyByDto_NthWeekdayCopyWith<$Res> {
  _$MonthlyByDto_NthWeekdayCopyWithImpl(this._self, this._then);

  final MonthlyByDto_NthWeekday _self;
  final $Res Function(MonthlyByDto_NthWeekday) _then;

/// Create a copy of MonthlyByDto
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? n = null,Object? weekday = null,}) {
  return _then(MonthlyByDto_NthWeekday(
n: null == n ? _self.n : n // ignore: cast_nullable_to_non_nullable
as int,weekday: null == weekday ? _self.weekday : weekday // ignore: cast_nullable_to_non_nullable
as WeekdayDto,
  ));
}


}

/// @nodoc
mixin _$PatchDate {





@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is PatchDate);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
  return 'PatchDate()';
}


}

/// @nodoc
class $PatchDateCopyWith<$Res>  {
$PatchDateCopyWith(PatchDate _, $Res Function(PatchDate) __);
}


/// Adds pattern-matching-related methods to [PatchDate].
extension PatchDatePatterns on PatchDate {
/// A variant of `map` that fallback to returning `orElse`.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case _:
///     return orElse();
/// }
/// ```

@optionalTypeArgs TResult maybeMap<TResult extends Object?>({TResult Function( PatchDate_Keep value)?  keep,TResult Function( PatchDate_Clear value)?  clear,TResult Function( PatchDate_Set value)?  set_,required TResult orElse(),}){
final _that = this;
switch (_that) {
case PatchDate_Keep() when keep != null:
return keep(_that);case PatchDate_Clear() when clear != null:
return clear(_that);case PatchDate_Set() when set_ != null:
return set_(_that);case _:
  return orElse();

}
}
/// A `switch`-like method, using callbacks.
///
/// Callbacks receives the raw object, upcasted.
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case final Subclass2 value:
///     return ...;
/// }
/// ```

@optionalTypeArgs TResult map<TResult extends Object?>({required TResult Function( PatchDate_Keep value)  keep,required TResult Function( PatchDate_Clear value)  clear,required TResult Function( PatchDate_Set value)  set_,}){
final _that = this;
switch (_that) {
case PatchDate_Keep():
return keep(_that);case PatchDate_Clear():
return clear(_that);case PatchDate_Set():
return set_(_that);}
}
/// A variant of `map` that fallback to returning `null`.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case _:
///     return null;
/// }
/// ```

@optionalTypeArgs TResult? mapOrNull<TResult extends Object?>({TResult? Function( PatchDate_Keep value)?  keep,TResult? Function( PatchDate_Clear value)?  clear,TResult? Function( PatchDate_Set value)?  set_,}){
final _that = this;
switch (_that) {
case PatchDate_Keep() when keep != null:
return keep(_that);case PatchDate_Clear() when clear != null:
return clear(_that);case PatchDate_Set() when set_ != null:
return set_(_that);case _:
  return null;

}
}
/// A variant of `when` that fallback to an `orElse` callback.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case _:
///     return orElse();
/// }
/// ```

@optionalTypeArgs TResult maybeWhen<TResult extends Object?>({TResult Function()?  keep,TResult Function()?  clear,TResult Function( String field0)?  set_,required TResult orElse(),}) {final _that = this;
switch (_that) {
case PatchDate_Keep() when keep != null:
return keep();case PatchDate_Clear() when clear != null:
return clear();case PatchDate_Set() when set_ != null:
return set_(_that.field0);case _:
  return orElse();

}
}
/// A `switch`-like method, using callbacks.
///
/// As opposed to `map`, this offers destructuring.
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case Subclass2(:final field2):
///     return ...;
/// }
/// ```

@optionalTypeArgs TResult when<TResult extends Object?>({required TResult Function()  keep,required TResult Function()  clear,required TResult Function( String field0)  set_,}) {final _that = this;
switch (_that) {
case PatchDate_Keep():
return keep();case PatchDate_Clear():
return clear();case PatchDate_Set():
return set_(_that.field0);}
}
/// A variant of `when` that fallback to returning `null`
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case _:
///     return null;
/// }
/// ```

@optionalTypeArgs TResult? whenOrNull<TResult extends Object?>({TResult? Function()?  keep,TResult? Function()?  clear,TResult? Function( String field0)?  set_,}) {final _that = this;
switch (_that) {
case PatchDate_Keep() when keep != null:
return keep();case PatchDate_Clear() when clear != null:
return clear();case PatchDate_Set() when set_ != null:
return set_(_that.field0);case _:
  return null;

}
}

}

/// @nodoc


class PatchDate_Keep extends PatchDate {
  const PatchDate_Keep(): super._();
  






@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is PatchDate_Keep);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
  return 'PatchDate.keep()';
}


}




/// @nodoc


class PatchDate_Clear extends PatchDate {
  const PatchDate_Clear(): super._();
  






@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is PatchDate_Clear);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
  return 'PatchDate.clear()';
}


}




/// @nodoc


class PatchDate_Set extends PatchDate {
  const PatchDate_Set(this.field0): super._();
  

 final  String field0;

/// Create a copy of PatchDate
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$PatchDate_SetCopyWith<PatchDate_Set> get copyWith => _$PatchDate_SetCopyWithImpl<PatchDate_Set>(this, _$identity);



@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is PatchDate_Set&&(identical(other.field0, field0) || other.field0 == field0));
}


@override
int get hashCode => Object.hash(runtimeType,field0);

@override
String toString() {
  return 'PatchDate.set_(field0: $field0)';
}


}

/// @nodoc
abstract mixin class $PatchDate_SetCopyWith<$Res> implements $PatchDateCopyWith<$Res> {
  factory $PatchDate_SetCopyWith(PatchDate_Set value, $Res Function(PatchDate_Set) _then) = _$PatchDate_SetCopyWithImpl;
@useResult
$Res call({
 String field0
});




}
/// @nodoc
class _$PatchDate_SetCopyWithImpl<$Res>
    implements $PatchDate_SetCopyWith<$Res> {
  _$PatchDate_SetCopyWithImpl(this._self, this._then);

  final PatchDate_Set _self;
  final $Res Function(PatchDate_Set) _then;

/// Create a copy of PatchDate
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? field0 = null,}) {
  return _then(PatchDate_Set(
null == field0 ? _self.field0 : field0 // ignore: cast_nullable_to_non_nullable
as String,
  ));
}


}

/// @nodoc
mixin _$PatchNag {





@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is PatchNag);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
  return 'PatchNag()';
}


}

/// @nodoc
class $PatchNagCopyWith<$Res>  {
$PatchNagCopyWith(PatchNag _, $Res Function(PatchNag) __);
}


/// Adds pattern-matching-related methods to [PatchNag].
extension PatchNagPatterns on PatchNag {
/// A variant of `map` that fallback to returning `orElse`.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case _:
///     return orElse();
/// }
/// ```

@optionalTypeArgs TResult maybeMap<TResult extends Object?>({TResult Function( PatchNag_Keep value)?  keep,TResult Function( PatchNag_Clear value)?  clear,TResult Function( PatchNag_Set value)?  set_,required TResult orElse(),}){
final _that = this;
switch (_that) {
case PatchNag_Keep() when keep != null:
return keep(_that);case PatchNag_Clear() when clear != null:
return clear(_that);case PatchNag_Set() when set_ != null:
return set_(_that);case _:
  return orElse();

}
}
/// A `switch`-like method, using callbacks.
///
/// Callbacks receives the raw object, upcasted.
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case final Subclass2 value:
///     return ...;
/// }
/// ```

@optionalTypeArgs TResult map<TResult extends Object?>({required TResult Function( PatchNag_Keep value)  keep,required TResult Function( PatchNag_Clear value)  clear,required TResult Function( PatchNag_Set value)  set_,}){
final _that = this;
switch (_that) {
case PatchNag_Keep():
return keep(_that);case PatchNag_Clear():
return clear(_that);case PatchNag_Set():
return set_(_that);}
}
/// A variant of `map` that fallback to returning `null`.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case _:
///     return null;
/// }
/// ```

@optionalTypeArgs TResult? mapOrNull<TResult extends Object?>({TResult? Function( PatchNag_Keep value)?  keep,TResult? Function( PatchNag_Clear value)?  clear,TResult? Function( PatchNag_Set value)?  set_,}){
final _that = this;
switch (_that) {
case PatchNag_Keep() when keep != null:
return keep(_that);case PatchNag_Clear() when clear != null:
return clear(_that);case PatchNag_Set() when set_ != null:
return set_(_that);case _:
  return null;

}
}
/// A variant of `when` that fallback to an `orElse` callback.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case _:
///     return orElse();
/// }
/// ```

@optionalTypeArgs TResult maybeWhen<TResult extends Object?>({TResult Function()?  keep,TResult Function()?  clear,TResult Function( int field0)?  set_,required TResult orElse(),}) {final _that = this;
switch (_that) {
case PatchNag_Keep() when keep != null:
return keep();case PatchNag_Clear() when clear != null:
return clear();case PatchNag_Set() when set_ != null:
return set_(_that.field0);case _:
  return orElse();

}
}
/// A `switch`-like method, using callbacks.
///
/// As opposed to `map`, this offers destructuring.
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case Subclass2(:final field2):
///     return ...;
/// }
/// ```

@optionalTypeArgs TResult when<TResult extends Object?>({required TResult Function()  keep,required TResult Function()  clear,required TResult Function( int field0)  set_,}) {final _that = this;
switch (_that) {
case PatchNag_Keep():
return keep();case PatchNag_Clear():
return clear();case PatchNag_Set():
return set_(_that.field0);}
}
/// A variant of `when` that fallback to returning `null`
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case _:
///     return null;
/// }
/// ```

@optionalTypeArgs TResult? whenOrNull<TResult extends Object?>({TResult? Function()?  keep,TResult? Function()?  clear,TResult? Function( int field0)?  set_,}) {final _that = this;
switch (_that) {
case PatchNag_Keep() when keep != null:
return keep();case PatchNag_Clear() when clear != null:
return clear();case PatchNag_Set() when set_ != null:
return set_(_that.field0);case _:
  return null;

}
}

}

/// @nodoc


class PatchNag_Keep extends PatchNag {
  const PatchNag_Keep(): super._();
  






@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is PatchNag_Keep);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
  return 'PatchNag.keep()';
}


}




/// @nodoc


class PatchNag_Clear extends PatchNag {
  const PatchNag_Clear(): super._();
  






@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is PatchNag_Clear);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
  return 'PatchNag.clear()';
}


}




/// @nodoc


class PatchNag_Set extends PatchNag {
  const PatchNag_Set(this.field0): super._();
  

 final  int field0;

/// Create a copy of PatchNag
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$PatchNag_SetCopyWith<PatchNag_Set> get copyWith => _$PatchNag_SetCopyWithImpl<PatchNag_Set>(this, _$identity);



@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is PatchNag_Set&&(identical(other.field0, field0) || other.field0 == field0));
}


@override
int get hashCode => Object.hash(runtimeType,field0);

@override
String toString() {
  return 'PatchNag.set_(field0: $field0)';
}


}

/// @nodoc
abstract mixin class $PatchNag_SetCopyWith<$Res> implements $PatchNagCopyWith<$Res> {
  factory $PatchNag_SetCopyWith(PatchNag_Set value, $Res Function(PatchNag_Set) _then) = _$PatchNag_SetCopyWithImpl;
@useResult
$Res call({
 int field0
});




}
/// @nodoc
class _$PatchNag_SetCopyWithImpl<$Res>
    implements $PatchNag_SetCopyWith<$Res> {
  _$PatchNag_SetCopyWithImpl(this._self, this._then);

  final PatchNag_Set _self;
  final $Res Function(PatchNag_Set) _then;

/// Create a copy of PatchNag
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? field0 = null,}) {
  return _then(PatchNag_Set(
null == field0 ? _self.field0 : field0 // ignore: cast_nullable_to_non_nullable
as int,
  ));
}


}

/// @nodoc
mixin _$PatchPriority {





@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is PatchPriority);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
  return 'PatchPriority()';
}


}

/// @nodoc
class $PatchPriorityCopyWith<$Res>  {
$PatchPriorityCopyWith(PatchPriority _, $Res Function(PatchPriority) __);
}


/// Adds pattern-matching-related methods to [PatchPriority].
extension PatchPriorityPatterns on PatchPriority {
/// A variant of `map` that fallback to returning `orElse`.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case _:
///     return orElse();
/// }
/// ```

@optionalTypeArgs TResult maybeMap<TResult extends Object?>({TResult Function( PatchPriority_Keep value)?  keep,TResult Function( PatchPriority_Clear value)?  clear,TResult Function( PatchPriority_Set value)?  set_,required TResult orElse(),}){
final _that = this;
switch (_that) {
case PatchPriority_Keep() when keep != null:
return keep(_that);case PatchPriority_Clear() when clear != null:
return clear(_that);case PatchPriority_Set() when set_ != null:
return set_(_that);case _:
  return orElse();

}
}
/// A `switch`-like method, using callbacks.
///
/// Callbacks receives the raw object, upcasted.
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case final Subclass2 value:
///     return ...;
/// }
/// ```

@optionalTypeArgs TResult map<TResult extends Object?>({required TResult Function( PatchPriority_Keep value)  keep,required TResult Function( PatchPriority_Clear value)  clear,required TResult Function( PatchPriority_Set value)  set_,}){
final _that = this;
switch (_that) {
case PatchPriority_Keep():
return keep(_that);case PatchPriority_Clear():
return clear(_that);case PatchPriority_Set():
return set_(_that);}
}
/// A variant of `map` that fallback to returning `null`.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case _:
///     return null;
/// }
/// ```

@optionalTypeArgs TResult? mapOrNull<TResult extends Object?>({TResult? Function( PatchPriority_Keep value)?  keep,TResult? Function( PatchPriority_Clear value)?  clear,TResult? Function( PatchPriority_Set value)?  set_,}){
final _that = this;
switch (_that) {
case PatchPriority_Keep() when keep != null:
return keep(_that);case PatchPriority_Clear() when clear != null:
return clear(_that);case PatchPriority_Set() when set_ != null:
return set_(_that);case _:
  return null;

}
}
/// A variant of `when` that fallback to an `orElse` callback.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case _:
///     return orElse();
/// }
/// ```

@optionalTypeArgs TResult maybeWhen<TResult extends Object?>({TResult Function()?  keep,TResult Function()?  clear,TResult Function( String field0)?  set_,required TResult orElse(),}) {final _that = this;
switch (_that) {
case PatchPriority_Keep() when keep != null:
return keep();case PatchPriority_Clear() when clear != null:
return clear();case PatchPriority_Set() when set_ != null:
return set_(_that.field0);case _:
  return orElse();

}
}
/// A `switch`-like method, using callbacks.
///
/// As opposed to `map`, this offers destructuring.
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case Subclass2(:final field2):
///     return ...;
/// }
/// ```

@optionalTypeArgs TResult when<TResult extends Object?>({required TResult Function()  keep,required TResult Function()  clear,required TResult Function( String field0)  set_,}) {final _that = this;
switch (_that) {
case PatchPriority_Keep():
return keep();case PatchPriority_Clear():
return clear();case PatchPriority_Set():
return set_(_that.field0);}
}
/// A variant of `when` that fallback to returning `null`
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case _:
///     return null;
/// }
/// ```

@optionalTypeArgs TResult? whenOrNull<TResult extends Object?>({TResult? Function()?  keep,TResult? Function()?  clear,TResult? Function( String field0)?  set_,}) {final _that = this;
switch (_that) {
case PatchPriority_Keep() when keep != null:
return keep();case PatchPriority_Clear() when clear != null:
return clear();case PatchPriority_Set() when set_ != null:
return set_(_that.field0);case _:
  return null;

}
}

}

/// @nodoc


class PatchPriority_Keep extends PatchPriority {
  const PatchPriority_Keep(): super._();
  






@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is PatchPriority_Keep);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
  return 'PatchPriority.keep()';
}


}




/// @nodoc


class PatchPriority_Clear extends PatchPriority {
  const PatchPriority_Clear(): super._();
  






@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is PatchPriority_Clear);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
  return 'PatchPriority.clear()';
}


}




/// @nodoc


class PatchPriority_Set extends PatchPriority {
  const PatchPriority_Set(this.field0): super._();
  

 final  String field0;

/// Create a copy of PatchPriority
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$PatchPriority_SetCopyWith<PatchPriority_Set> get copyWith => _$PatchPriority_SetCopyWithImpl<PatchPriority_Set>(this, _$identity);



@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is PatchPriority_Set&&(identical(other.field0, field0) || other.field0 == field0));
}


@override
int get hashCode => Object.hash(runtimeType,field0);

@override
String toString() {
  return 'PatchPriority.set_(field0: $field0)';
}


}

/// @nodoc
abstract mixin class $PatchPriority_SetCopyWith<$Res> implements $PatchPriorityCopyWith<$Res> {
  factory $PatchPriority_SetCopyWith(PatchPriority_Set value, $Res Function(PatchPriority_Set) _then) = _$PatchPriority_SetCopyWithImpl;
@useResult
$Res call({
 String field0
});




}
/// @nodoc
class _$PatchPriority_SetCopyWithImpl<$Res>
    implements $PatchPriority_SetCopyWith<$Res> {
  _$PatchPriority_SetCopyWithImpl(this._self, this._then);

  final PatchPriority_Set _self;
  final $Res Function(PatchPriority_Set) _then;

/// Create a copy of PatchPriority
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? field0 = null,}) {
  return _then(PatchPriority_Set(
null == field0 ? _self.field0 : field0 // ignore: cast_nullable_to_non_nullable
as String,
  ));
}


}

/// @nodoc
mixin _$PatchRepeat {





@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is PatchRepeat);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
  return 'PatchRepeat()';
}


}

/// @nodoc
class $PatchRepeatCopyWith<$Res>  {
$PatchRepeatCopyWith(PatchRepeat _, $Res Function(PatchRepeat) __);
}


/// Adds pattern-matching-related methods to [PatchRepeat].
extension PatchRepeatPatterns on PatchRepeat {
/// A variant of `map` that fallback to returning `orElse`.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case _:
///     return orElse();
/// }
/// ```

@optionalTypeArgs TResult maybeMap<TResult extends Object?>({TResult Function( PatchRepeat_Keep value)?  keep,TResult Function( PatchRepeat_Clear value)?  clear,TResult Function( PatchRepeat_Set value)?  set_,required TResult orElse(),}){
final _that = this;
switch (_that) {
case PatchRepeat_Keep() when keep != null:
return keep(_that);case PatchRepeat_Clear() when clear != null:
return clear(_that);case PatchRepeat_Set() when set_ != null:
return set_(_that);case _:
  return orElse();

}
}
/// A `switch`-like method, using callbacks.
///
/// Callbacks receives the raw object, upcasted.
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case final Subclass2 value:
///     return ...;
/// }
/// ```

@optionalTypeArgs TResult map<TResult extends Object?>({required TResult Function( PatchRepeat_Keep value)  keep,required TResult Function( PatchRepeat_Clear value)  clear,required TResult Function( PatchRepeat_Set value)  set_,}){
final _that = this;
switch (_that) {
case PatchRepeat_Keep():
return keep(_that);case PatchRepeat_Clear():
return clear(_that);case PatchRepeat_Set():
return set_(_that);}
}
/// A variant of `map` that fallback to returning `null`.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case _:
///     return null;
/// }
/// ```

@optionalTypeArgs TResult? mapOrNull<TResult extends Object?>({TResult? Function( PatchRepeat_Keep value)?  keep,TResult? Function( PatchRepeat_Clear value)?  clear,TResult? Function( PatchRepeat_Set value)?  set_,}){
final _that = this;
switch (_that) {
case PatchRepeat_Keep() when keep != null:
return keep(_that);case PatchRepeat_Clear() when clear != null:
return clear(_that);case PatchRepeat_Set() when set_ != null:
return set_(_that);case _:
  return null;

}
}
/// A variant of `when` that fallback to an `orElse` callback.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case _:
///     return orElse();
/// }
/// ```

@optionalTypeArgs TResult maybeWhen<TResult extends Object?>({TResult Function()?  keep,TResult Function()?  clear,TResult Function( RepeatRuleDto field0)?  set_,required TResult orElse(),}) {final _that = this;
switch (_that) {
case PatchRepeat_Keep() when keep != null:
return keep();case PatchRepeat_Clear() when clear != null:
return clear();case PatchRepeat_Set() when set_ != null:
return set_(_that.field0);case _:
  return orElse();

}
}
/// A `switch`-like method, using callbacks.
///
/// As opposed to `map`, this offers destructuring.
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case Subclass2(:final field2):
///     return ...;
/// }
/// ```

@optionalTypeArgs TResult when<TResult extends Object?>({required TResult Function()  keep,required TResult Function()  clear,required TResult Function( RepeatRuleDto field0)  set_,}) {final _that = this;
switch (_that) {
case PatchRepeat_Keep():
return keep();case PatchRepeat_Clear():
return clear();case PatchRepeat_Set():
return set_(_that.field0);}
}
/// A variant of `when` that fallback to returning `null`
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case _:
///     return null;
/// }
/// ```

@optionalTypeArgs TResult? whenOrNull<TResult extends Object?>({TResult? Function()?  keep,TResult? Function()?  clear,TResult? Function( RepeatRuleDto field0)?  set_,}) {final _that = this;
switch (_that) {
case PatchRepeat_Keep() when keep != null:
return keep();case PatchRepeat_Clear() when clear != null:
return clear();case PatchRepeat_Set() when set_ != null:
return set_(_that.field0);case _:
  return null;

}
}

}

/// @nodoc


class PatchRepeat_Keep extends PatchRepeat {
  const PatchRepeat_Keep(): super._();
  






@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is PatchRepeat_Keep);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
  return 'PatchRepeat.keep()';
}


}




/// @nodoc


class PatchRepeat_Clear extends PatchRepeat {
  const PatchRepeat_Clear(): super._();
  






@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is PatchRepeat_Clear);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
  return 'PatchRepeat.clear()';
}


}




/// @nodoc


class PatchRepeat_Set extends PatchRepeat {
  const PatchRepeat_Set(this.field0): super._();
  

 final  RepeatRuleDto field0;

/// Create a copy of PatchRepeat
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$PatchRepeat_SetCopyWith<PatchRepeat_Set> get copyWith => _$PatchRepeat_SetCopyWithImpl<PatchRepeat_Set>(this, _$identity);



@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is PatchRepeat_Set&&(identical(other.field0, field0) || other.field0 == field0));
}


@override
int get hashCode => Object.hash(runtimeType,field0);

@override
String toString() {
  return 'PatchRepeat.set_(field0: $field0)';
}


}

/// @nodoc
abstract mixin class $PatchRepeat_SetCopyWith<$Res> implements $PatchRepeatCopyWith<$Res> {
  factory $PatchRepeat_SetCopyWith(PatchRepeat_Set value, $Res Function(PatchRepeat_Set) _then) = _$PatchRepeat_SetCopyWithImpl;
@useResult
$Res call({
 RepeatRuleDto field0
});




}
/// @nodoc
class _$PatchRepeat_SetCopyWithImpl<$Res>
    implements $PatchRepeat_SetCopyWith<$Res> {
  _$PatchRepeat_SetCopyWithImpl(this._self, this._then);

  final PatchRepeat_Set _self;
  final $Res Function(PatchRepeat_Set) _then;

/// Create a copy of PatchRepeat
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? field0 = null,}) {
  return _then(PatchRepeat_Set(
null == field0 ? _self.field0 : field0 // ignore: cast_nullable_to_non_nullable
as RepeatRuleDto,
  ));
}


}

/// @nodoc
mixin _$PatchWhen {





@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is PatchWhen);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
  return 'PatchWhen()';
}


}

/// @nodoc
class $PatchWhenCopyWith<$Res>  {
$PatchWhenCopyWith(PatchWhen _, $Res Function(PatchWhen) __);
}


/// Adds pattern-matching-related methods to [PatchWhen].
extension PatchWhenPatterns on PatchWhen {
/// A variant of `map` that fallback to returning `orElse`.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case _:
///     return orElse();
/// }
/// ```

@optionalTypeArgs TResult maybeMap<TResult extends Object?>({TResult Function( PatchWhen_Keep value)?  keep,TResult Function( PatchWhen_Clear value)?  clear,TResult Function( PatchWhen_Set value)?  set_,required TResult orElse(),}){
final _that = this;
switch (_that) {
case PatchWhen_Keep() when keep != null:
return keep(_that);case PatchWhen_Clear() when clear != null:
return clear(_that);case PatchWhen_Set() when set_ != null:
return set_(_that);case _:
  return orElse();

}
}
/// A `switch`-like method, using callbacks.
///
/// Callbacks receives the raw object, upcasted.
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case final Subclass2 value:
///     return ...;
/// }
/// ```

@optionalTypeArgs TResult map<TResult extends Object?>({required TResult Function( PatchWhen_Keep value)  keep,required TResult Function( PatchWhen_Clear value)  clear,required TResult Function( PatchWhen_Set value)  set_,}){
final _that = this;
switch (_that) {
case PatchWhen_Keep():
return keep(_that);case PatchWhen_Clear():
return clear(_that);case PatchWhen_Set():
return set_(_that);}
}
/// A variant of `map` that fallback to returning `null`.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case _:
///     return null;
/// }
/// ```

@optionalTypeArgs TResult? mapOrNull<TResult extends Object?>({TResult? Function( PatchWhen_Keep value)?  keep,TResult? Function( PatchWhen_Clear value)?  clear,TResult? Function( PatchWhen_Set value)?  set_,}){
final _that = this;
switch (_that) {
case PatchWhen_Keep() when keep != null:
return keep(_that);case PatchWhen_Clear() when clear != null:
return clear(_that);case PatchWhen_Set() when set_ != null:
return set_(_that);case _:
  return null;

}
}
/// A variant of `when` that fallback to an `orElse` callback.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case _:
///     return orElse();
/// }
/// ```

@optionalTypeArgs TResult maybeWhen<TResult extends Object?>({TResult Function()?  keep,TResult Function()?  clear,TResult Function( WhenDto field0)?  set_,required TResult orElse(),}) {final _that = this;
switch (_that) {
case PatchWhen_Keep() when keep != null:
return keep();case PatchWhen_Clear() when clear != null:
return clear();case PatchWhen_Set() when set_ != null:
return set_(_that.field0);case _:
  return orElse();

}
}
/// A `switch`-like method, using callbacks.
///
/// As opposed to `map`, this offers destructuring.
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case Subclass2(:final field2):
///     return ...;
/// }
/// ```

@optionalTypeArgs TResult when<TResult extends Object?>({required TResult Function()  keep,required TResult Function()  clear,required TResult Function( WhenDto field0)  set_,}) {final _that = this;
switch (_that) {
case PatchWhen_Keep():
return keep();case PatchWhen_Clear():
return clear();case PatchWhen_Set():
return set_(_that.field0);}
}
/// A variant of `when` that fallback to returning `null`
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case _:
///     return null;
/// }
/// ```

@optionalTypeArgs TResult? whenOrNull<TResult extends Object?>({TResult? Function()?  keep,TResult? Function()?  clear,TResult? Function( WhenDto field0)?  set_,}) {final _that = this;
switch (_that) {
case PatchWhen_Keep() when keep != null:
return keep();case PatchWhen_Clear() when clear != null:
return clear();case PatchWhen_Set() when set_ != null:
return set_(_that.field0);case _:
  return null;

}
}

}

/// @nodoc


class PatchWhen_Keep extends PatchWhen {
  const PatchWhen_Keep(): super._();
  






@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is PatchWhen_Keep);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
  return 'PatchWhen.keep()';
}


}




/// @nodoc


class PatchWhen_Clear extends PatchWhen {
  const PatchWhen_Clear(): super._();
  






@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is PatchWhen_Clear);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
  return 'PatchWhen.clear()';
}


}




/// @nodoc


class PatchWhen_Set extends PatchWhen {
  const PatchWhen_Set(this.field0): super._();
  

 final  WhenDto field0;

/// Create a copy of PatchWhen
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$PatchWhen_SetCopyWith<PatchWhen_Set> get copyWith => _$PatchWhen_SetCopyWithImpl<PatchWhen_Set>(this, _$identity);



@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is PatchWhen_Set&&(identical(other.field0, field0) || other.field0 == field0));
}


@override
int get hashCode => Object.hash(runtimeType,field0);

@override
String toString() {
  return 'PatchWhen.set_(field0: $field0)';
}


}

/// @nodoc
abstract mixin class $PatchWhen_SetCopyWith<$Res> implements $PatchWhenCopyWith<$Res> {
  factory $PatchWhen_SetCopyWith(PatchWhen_Set value, $Res Function(PatchWhen_Set) _then) = _$PatchWhen_SetCopyWithImpl;
@useResult
$Res call({
 WhenDto field0
});


$WhenDtoCopyWith<$Res> get field0;

}
/// @nodoc
class _$PatchWhen_SetCopyWithImpl<$Res>
    implements $PatchWhen_SetCopyWith<$Res> {
  _$PatchWhen_SetCopyWithImpl(this._self, this._then);

  final PatchWhen_Set _self;
  final $Res Function(PatchWhen_Set) _then;

/// Create a copy of PatchWhen
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? field0 = null,}) {
  return _then(PatchWhen_Set(
null == field0 ? _self.field0 : field0 // ignore: cast_nullable_to_non_nullable
as WhenDto,
  ));
}

/// Create a copy of PatchWhen
/// with the given fields replaced by the non-null parameter values.
@override
@pragma('vm:prefer-inline')
$WhenDtoCopyWith<$Res> get field0 {
  
  return $WhenDtoCopyWith<$Res>(_self.field0, (value) {
    return _then(_self.copyWith(field0: value));
  });
}
}

/// @nodoc
mixin _$RepeatEndDto {





@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is RepeatEndDto);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
  return 'RepeatEndDto()';
}


}

/// @nodoc
class $RepeatEndDtoCopyWith<$Res>  {
$RepeatEndDtoCopyWith(RepeatEndDto _, $Res Function(RepeatEndDto) __);
}


/// Adds pattern-matching-related methods to [RepeatEndDto].
extension RepeatEndDtoPatterns on RepeatEndDto {
/// A variant of `map` that fallback to returning `orElse`.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case _:
///     return orElse();
/// }
/// ```

@optionalTypeArgs TResult maybeMap<TResult extends Object?>({TResult Function( RepeatEndDto_Never value)?  never,TResult Function( RepeatEndDto_On value)?  on_,TResult Function( RepeatEndDto_After value)?  after,required TResult orElse(),}){
final _that = this;
switch (_that) {
case RepeatEndDto_Never() when never != null:
return never(_that);case RepeatEndDto_On() when on_ != null:
return on_(_that);case RepeatEndDto_After() when after != null:
return after(_that);case _:
  return orElse();

}
}
/// A `switch`-like method, using callbacks.
///
/// Callbacks receives the raw object, upcasted.
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case final Subclass2 value:
///     return ...;
/// }
/// ```

@optionalTypeArgs TResult map<TResult extends Object?>({required TResult Function( RepeatEndDto_Never value)  never,required TResult Function( RepeatEndDto_On value)  on_,required TResult Function( RepeatEndDto_After value)  after,}){
final _that = this;
switch (_that) {
case RepeatEndDto_Never():
return never(_that);case RepeatEndDto_On():
return on_(_that);case RepeatEndDto_After():
return after(_that);}
}
/// A variant of `map` that fallback to returning `null`.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case _:
///     return null;
/// }
/// ```

@optionalTypeArgs TResult? mapOrNull<TResult extends Object?>({TResult? Function( RepeatEndDto_Never value)?  never,TResult? Function( RepeatEndDto_On value)?  on_,TResult? Function( RepeatEndDto_After value)?  after,}){
final _that = this;
switch (_that) {
case RepeatEndDto_Never() when never != null:
return never(_that);case RepeatEndDto_On() when on_ != null:
return on_(_that);case RepeatEndDto_After() when after != null:
return after(_that);case _:
  return null;

}
}
/// A variant of `when` that fallback to an `orElse` callback.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case _:
///     return orElse();
/// }
/// ```

@optionalTypeArgs TResult maybeWhen<TResult extends Object?>({TResult Function()?  never,TResult Function( String field0)?  on_,TResult Function( int field0)?  after,required TResult orElse(),}) {final _that = this;
switch (_that) {
case RepeatEndDto_Never() when never != null:
return never();case RepeatEndDto_On() when on_ != null:
return on_(_that.field0);case RepeatEndDto_After() when after != null:
return after(_that.field0);case _:
  return orElse();

}
}
/// A `switch`-like method, using callbacks.
///
/// As opposed to `map`, this offers destructuring.
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case Subclass2(:final field2):
///     return ...;
/// }
/// ```

@optionalTypeArgs TResult when<TResult extends Object?>({required TResult Function()  never,required TResult Function( String field0)  on_,required TResult Function( int field0)  after,}) {final _that = this;
switch (_that) {
case RepeatEndDto_Never():
return never();case RepeatEndDto_On():
return on_(_that.field0);case RepeatEndDto_After():
return after(_that.field0);}
}
/// A variant of `when` that fallback to returning `null`
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case _:
///     return null;
/// }
/// ```

@optionalTypeArgs TResult? whenOrNull<TResult extends Object?>({TResult? Function()?  never,TResult? Function( String field0)?  on_,TResult? Function( int field0)?  after,}) {final _that = this;
switch (_that) {
case RepeatEndDto_Never() when never != null:
return never();case RepeatEndDto_On() when on_ != null:
return on_(_that.field0);case RepeatEndDto_After() when after != null:
return after(_that.field0);case _:
  return null;

}
}

}

/// @nodoc


class RepeatEndDto_Never extends RepeatEndDto {
  const RepeatEndDto_Never(): super._();
  






@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is RepeatEndDto_Never);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
  return 'RepeatEndDto.never()';
}


}




/// @nodoc


class RepeatEndDto_On extends RepeatEndDto {
  const RepeatEndDto_On(this.field0): super._();
  

 final  String field0;

/// Create a copy of RepeatEndDto
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$RepeatEndDto_OnCopyWith<RepeatEndDto_On> get copyWith => _$RepeatEndDto_OnCopyWithImpl<RepeatEndDto_On>(this, _$identity);



@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is RepeatEndDto_On&&(identical(other.field0, field0) || other.field0 == field0));
}


@override
int get hashCode => Object.hash(runtimeType,field0);

@override
String toString() {
  return 'RepeatEndDto.on_(field0: $field0)';
}


}

/// @nodoc
abstract mixin class $RepeatEndDto_OnCopyWith<$Res> implements $RepeatEndDtoCopyWith<$Res> {
  factory $RepeatEndDto_OnCopyWith(RepeatEndDto_On value, $Res Function(RepeatEndDto_On) _then) = _$RepeatEndDto_OnCopyWithImpl;
@useResult
$Res call({
 String field0
});




}
/// @nodoc
class _$RepeatEndDto_OnCopyWithImpl<$Res>
    implements $RepeatEndDto_OnCopyWith<$Res> {
  _$RepeatEndDto_OnCopyWithImpl(this._self, this._then);

  final RepeatEndDto_On _self;
  final $Res Function(RepeatEndDto_On) _then;

/// Create a copy of RepeatEndDto
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? field0 = null,}) {
  return _then(RepeatEndDto_On(
null == field0 ? _self.field0 : field0 // ignore: cast_nullable_to_non_nullable
as String,
  ));
}


}

/// @nodoc


class RepeatEndDto_After extends RepeatEndDto {
  const RepeatEndDto_After(this.field0): super._();
  

 final  int field0;

/// Create a copy of RepeatEndDto
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$RepeatEndDto_AfterCopyWith<RepeatEndDto_After> get copyWith => _$RepeatEndDto_AfterCopyWithImpl<RepeatEndDto_After>(this, _$identity);



@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is RepeatEndDto_After&&(identical(other.field0, field0) || other.field0 == field0));
}


@override
int get hashCode => Object.hash(runtimeType,field0);

@override
String toString() {
  return 'RepeatEndDto.after(field0: $field0)';
}


}

/// @nodoc
abstract mixin class $RepeatEndDto_AfterCopyWith<$Res> implements $RepeatEndDtoCopyWith<$Res> {
  factory $RepeatEndDto_AfterCopyWith(RepeatEndDto_After value, $Res Function(RepeatEndDto_After) _then) = _$RepeatEndDto_AfterCopyWithImpl;
@useResult
$Res call({
 int field0
});




}
/// @nodoc
class _$RepeatEndDto_AfterCopyWithImpl<$Res>
    implements $RepeatEndDto_AfterCopyWith<$Res> {
  _$RepeatEndDto_AfterCopyWithImpl(this._self, this._then);

  final RepeatEndDto_After _self;
  final $Res Function(RepeatEndDto_After) _then;

/// Create a copy of RepeatEndDto
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? field0 = null,}) {
  return _then(RepeatEndDto_After(
null == field0 ? _self.field0 : field0 // ignore: cast_nullable_to_non_nullable
as int,
  ));
}


}

/// @nodoc
mixin _$TokenExpiryDto {





@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is TokenExpiryDto);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
  return 'TokenExpiryDto()';
}


}

/// @nodoc
class $TokenExpiryDtoCopyWith<$Res>  {
$TokenExpiryDtoCopyWith(TokenExpiryDto _, $Res Function(TokenExpiryDto) __);
}


/// Adds pattern-matching-related methods to [TokenExpiryDto].
extension TokenExpiryDtoPatterns on TokenExpiryDto {
/// A variant of `map` that fallback to returning `orElse`.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case _:
///     return orElse();
/// }
/// ```

@optionalTypeArgs TResult maybeMap<TResult extends Object?>({TResult Function( TokenExpiryDto_Never value)?  never,TResult Function( TokenExpiryDto_Days value)?  days,TResult Function( TokenExpiryDto_Through value)?  through,required TResult orElse(),}){
final _that = this;
switch (_that) {
case TokenExpiryDto_Never() when never != null:
return never(_that);case TokenExpiryDto_Days() when days != null:
return days(_that);case TokenExpiryDto_Through() when through != null:
return through(_that);case _:
  return orElse();

}
}
/// A `switch`-like method, using callbacks.
///
/// Callbacks receives the raw object, upcasted.
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case final Subclass2 value:
///     return ...;
/// }
/// ```

@optionalTypeArgs TResult map<TResult extends Object?>({required TResult Function( TokenExpiryDto_Never value)  never,required TResult Function( TokenExpiryDto_Days value)  days,required TResult Function( TokenExpiryDto_Through value)  through,}){
final _that = this;
switch (_that) {
case TokenExpiryDto_Never():
return never(_that);case TokenExpiryDto_Days():
return days(_that);case TokenExpiryDto_Through():
return through(_that);}
}
/// A variant of `map` that fallback to returning `null`.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case _:
///     return null;
/// }
/// ```

@optionalTypeArgs TResult? mapOrNull<TResult extends Object?>({TResult? Function( TokenExpiryDto_Never value)?  never,TResult? Function( TokenExpiryDto_Days value)?  days,TResult? Function( TokenExpiryDto_Through value)?  through,}){
final _that = this;
switch (_that) {
case TokenExpiryDto_Never() when never != null:
return never(_that);case TokenExpiryDto_Days() when days != null:
return days(_that);case TokenExpiryDto_Through() when through != null:
return through(_that);case _:
  return null;

}
}
/// A variant of `when` that fallback to an `orElse` callback.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case _:
///     return orElse();
/// }
/// ```

@optionalTypeArgs TResult maybeWhen<TResult extends Object?>({TResult Function()?  never,TResult Function( int field0)?  days,TResult Function( String date,  String tz)?  through,required TResult orElse(),}) {final _that = this;
switch (_that) {
case TokenExpiryDto_Never() when never != null:
return never();case TokenExpiryDto_Days() when days != null:
return days(_that.field0);case TokenExpiryDto_Through() when through != null:
return through(_that.date,_that.tz);case _:
  return orElse();

}
}
/// A `switch`-like method, using callbacks.
///
/// As opposed to `map`, this offers destructuring.
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case Subclass2(:final field2):
///     return ...;
/// }
/// ```

@optionalTypeArgs TResult when<TResult extends Object?>({required TResult Function()  never,required TResult Function( int field0)  days,required TResult Function( String date,  String tz)  through,}) {final _that = this;
switch (_that) {
case TokenExpiryDto_Never():
return never();case TokenExpiryDto_Days():
return days(_that.field0);case TokenExpiryDto_Through():
return through(_that.date,_that.tz);}
}
/// A variant of `when` that fallback to returning `null`
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case _:
///     return null;
/// }
/// ```

@optionalTypeArgs TResult? whenOrNull<TResult extends Object?>({TResult? Function()?  never,TResult? Function( int field0)?  days,TResult? Function( String date,  String tz)?  through,}) {final _that = this;
switch (_that) {
case TokenExpiryDto_Never() when never != null:
return never();case TokenExpiryDto_Days() when days != null:
return days(_that.field0);case TokenExpiryDto_Through() when through != null:
return through(_that.date,_that.tz);case _:
  return null;

}
}

}

/// @nodoc


class TokenExpiryDto_Never extends TokenExpiryDto {
  const TokenExpiryDto_Never(): super._();
  






@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is TokenExpiryDto_Never);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
  return 'TokenExpiryDto.never()';
}


}




/// @nodoc


class TokenExpiryDto_Days extends TokenExpiryDto {
  const TokenExpiryDto_Days(this.field0): super._();
  

 final  int field0;

/// Create a copy of TokenExpiryDto
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$TokenExpiryDto_DaysCopyWith<TokenExpiryDto_Days> get copyWith => _$TokenExpiryDto_DaysCopyWithImpl<TokenExpiryDto_Days>(this, _$identity);



@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is TokenExpiryDto_Days&&(identical(other.field0, field0) || other.field0 == field0));
}


@override
int get hashCode => Object.hash(runtimeType,field0);

@override
String toString() {
  return 'TokenExpiryDto.days(field0: $field0)';
}


}

/// @nodoc
abstract mixin class $TokenExpiryDto_DaysCopyWith<$Res> implements $TokenExpiryDtoCopyWith<$Res> {
  factory $TokenExpiryDto_DaysCopyWith(TokenExpiryDto_Days value, $Res Function(TokenExpiryDto_Days) _then) = _$TokenExpiryDto_DaysCopyWithImpl;
@useResult
$Res call({
 int field0
});




}
/// @nodoc
class _$TokenExpiryDto_DaysCopyWithImpl<$Res>
    implements $TokenExpiryDto_DaysCopyWith<$Res> {
  _$TokenExpiryDto_DaysCopyWithImpl(this._self, this._then);

  final TokenExpiryDto_Days _self;
  final $Res Function(TokenExpiryDto_Days) _then;

/// Create a copy of TokenExpiryDto
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? field0 = null,}) {
  return _then(TokenExpiryDto_Days(
null == field0 ? _self.field0 : field0 // ignore: cast_nullable_to_non_nullable
as int,
  ));
}


}

/// @nodoc


class TokenExpiryDto_Through extends TokenExpiryDto {
  const TokenExpiryDto_Through({required this.date, required this.tz}): super._();
  

 final  String date;
 final  String tz;

/// Create a copy of TokenExpiryDto
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$TokenExpiryDto_ThroughCopyWith<TokenExpiryDto_Through> get copyWith => _$TokenExpiryDto_ThroughCopyWithImpl<TokenExpiryDto_Through>(this, _$identity);



@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is TokenExpiryDto_Through&&(identical(other.date, date) || other.date == date)&&(identical(other.tz, tz) || other.tz == tz));
}


@override
int get hashCode => Object.hash(runtimeType,date,tz);

@override
String toString() {
  return 'TokenExpiryDto.through(date: $date, tz: $tz)';
}


}

/// @nodoc
abstract mixin class $TokenExpiryDto_ThroughCopyWith<$Res> implements $TokenExpiryDtoCopyWith<$Res> {
  factory $TokenExpiryDto_ThroughCopyWith(TokenExpiryDto_Through value, $Res Function(TokenExpiryDto_Through) _then) = _$TokenExpiryDto_ThroughCopyWithImpl;
@useResult
$Res call({
 String date, String tz
});




}
/// @nodoc
class _$TokenExpiryDto_ThroughCopyWithImpl<$Res>
    implements $TokenExpiryDto_ThroughCopyWith<$Res> {
  _$TokenExpiryDto_ThroughCopyWithImpl(this._self, this._then);

  final TokenExpiryDto_Through _self;
  final $Res Function(TokenExpiryDto_Through) _then;

/// Create a copy of TokenExpiryDto
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? date = null,Object? tz = null,}) {
  return _then(TokenExpiryDto_Through(
date: null == date ? _self.date : date // ignore: cast_nullable_to_non_nullable
as String,tz: null == tz ? _self.tz : tz // ignore: cast_nullable_to_non_nullable
as String,
  ));
}


}

/// @nodoc
mixin _$WhenDto {

 Object get field0;



@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is WhenDto&&const DeepCollectionEquality().equals(other.field0, field0));
}


@override
int get hashCode => Object.hash(runtimeType,const DeepCollectionEquality().hash(field0));

@override
String toString() {
  return 'WhenDto(field0: $field0)';
}


}

/// @nodoc
class $WhenDtoCopyWith<$Res>  {
$WhenDtoCopyWith(WhenDto _, $Res Function(WhenDto) __);
}


/// Adds pattern-matching-related methods to [WhenDto].
extension WhenDtoPatterns on WhenDto {
/// A variant of `map` that fallback to returning `orElse`.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case _:
///     return orElse();
/// }
/// ```

@optionalTypeArgs TResult maybeMap<TResult extends Object?>({TResult Function( WhenDto_AllDay value)?  allDay,TResult Function( WhenDto_At value)?  at,required TResult orElse(),}){
final _that = this;
switch (_that) {
case WhenDto_AllDay() when allDay != null:
return allDay(_that);case WhenDto_At() when at != null:
return at(_that);case _:
  return orElse();

}
}
/// A `switch`-like method, using callbacks.
///
/// Callbacks receives the raw object, upcasted.
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case final Subclass2 value:
///     return ...;
/// }
/// ```

@optionalTypeArgs TResult map<TResult extends Object?>({required TResult Function( WhenDto_AllDay value)  allDay,required TResult Function( WhenDto_At value)  at,}){
final _that = this;
switch (_that) {
case WhenDto_AllDay():
return allDay(_that);case WhenDto_At():
return at(_that);}
}
/// A variant of `map` that fallback to returning `null`.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case _:
///     return null;
/// }
/// ```

@optionalTypeArgs TResult? mapOrNull<TResult extends Object?>({TResult? Function( WhenDto_AllDay value)?  allDay,TResult? Function( WhenDto_At value)?  at,}){
final _that = this;
switch (_that) {
case WhenDto_AllDay() when allDay != null:
return allDay(_that);case WhenDto_At() when at != null:
return at(_that);case _:
  return null;

}
}
/// A variant of `when` that fallback to an `orElse` callback.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case _:
///     return orElse();
/// }
/// ```

@optionalTypeArgs TResult maybeWhen<TResult extends Object?>({TResult Function( String field0)?  allDay,TResult Function( PlatformInt64 field0)?  at,required TResult orElse(),}) {final _that = this;
switch (_that) {
case WhenDto_AllDay() when allDay != null:
return allDay(_that.field0);case WhenDto_At() when at != null:
return at(_that.field0);case _:
  return orElse();

}
}
/// A `switch`-like method, using callbacks.
///
/// As opposed to `map`, this offers destructuring.
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case Subclass2(:final field2):
///     return ...;
/// }
/// ```

@optionalTypeArgs TResult when<TResult extends Object?>({required TResult Function( String field0)  allDay,required TResult Function( PlatformInt64 field0)  at,}) {final _that = this;
switch (_that) {
case WhenDto_AllDay():
return allDay(_that.field0);case WhenDto_At():
return at(_that.field0);}
}
/// A variant of `when` that fallback to returning `null`
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case _:
///     return null;
/// }
/// ```

@optionalTypeArgs TResult? whenOrNull<TResult extends Object?>({TResult? Function( String field0)?  allDay,TResult? Function( PlatformInt64 field0)?  at,}) {final _that = this;
switch (_that) {
case WhenDto_AllDay() when allDay != null:
return allDay(_that.field0);case WhenDto_At() when at != null:
return at(_that.field0);case _:
  return null;

}
}

}

/// @nodoc


class WhenDto_AllDay extends WhenDto {
  const WhenDto_AllDay(this.field0): super._();
  

@override final  String field0;

/// Create a copy of WhenDto
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$WhenDto_AllDayCopyWith<WhenDto_AllDay> get copyWith => _$WhenDto_AllDayCopyWithImpl<WhenDto_AllDay>(this, _$identity);



@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is WhenDto_AllDay&&(identical(other.field0, field0) || other.field0 == field0));
}


@override
int get hashCode => Object.hash(runtimeType,field0);

@override
String toString() {
  return 'WhenDto.allDay(field0: $field0)';
}


}

/// @nodoc
abstract mixin class $WhenDto_AllDayCopyWith<$Res> implements $WhenDtoCopyWith<$Res> {
  factory $WhenDto_AllDayCopyWith(WhenDto_AllDay value, $Res Function(WhenDto_AllDay) _then) = _$WhenDto_AllDayCopyWithImpl;
@useResult
$Res call({
 String field0
});




}
/// @nodoc
class _$WhenDto_AllDayCopyWithImpl<$Res>
    implements $WhenDto_AllDayCopyWith<$Res> {
  _$WhenDto_AllDayCopyWithImpl(this._self, this._then);

  final WhenDto_AllDay _self;
  final $Res Function(WhenDto_AllDay) _then;

/// Create a copy of WhenDto
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? field0 = null,}) {
  return _then(WhenDto_AllDay(
null == field0 ? _self.field0 : field0 // ignore: cast_nullable_to_non_nullable
as String,
  ));
}


}

/// @nodoc


class WhenDto_At extends WhenDto {
  const WhenDto_At(this.field0): super._();
  

@override final  PlatformInt64 field0;

/// Create a copy of WhenDto
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$WhenDto_AtCopyWith<WhenDto_At> get copyWith => _$WhenDto_AtCopyWithImpl<WhenDto_At>(this, _$identity);



@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is WhenDto_At&&(identical(other.field0, field0) || other.field0 == field0));
}


@override
int get hashCode => Object.hash(runtimeType,field0);

@override
String toString() {
  return 'WhenDto.at(field0: $field0)';
}


}

/// @nodoc
abstract mixin class $WhenDto_AtCopyWith<$Res> implements $WhenDtoCopyWith<$Res> {
  factory $WhenDto_AtCopyWith(WhenDto_At value, $Res Function(WhenDto_At) _then) = _$WhenDto_AtCopyWithImpl;
@useResult
$Res call({
 PlatformInt64 field0
});




}
/// @nodoc
class _$WhenDto_AtCopyWithImpl<$Res>
    implements $WhenDto_AtCopyWith<$Res> {
  _$WhenDto_AtCopyWithImpl(this._self, this._then);

  final WhenDto_At _self;
  final $Res Function(WhenDto_At) _then;

/// Create a copy of WhenDto
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? field0 = null,}) {
  return _then(WhenDto_At(
null == field0 ? _self.field0 : field0 // ignore: cast_nullable_to_non_nullable
as PlatformInt64,
  ));
}


}

// dart format on
