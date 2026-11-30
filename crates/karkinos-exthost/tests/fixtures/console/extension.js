console.log('hello', 42, { a: 1 }, [1, 'x']);
console.info('info line');
console.warn('warn %s', 'line');
console.error(new Error('boom').message);

exports.activate = async () => {
  await null;
  console.log('activated %s %d', 'ok', 7);
};
