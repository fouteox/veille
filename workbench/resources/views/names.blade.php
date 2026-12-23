@foreach (range(1, 5) as $id)
{{ DB::scalar('select name from users where id = ?', [$id]) }}
@endforeach
