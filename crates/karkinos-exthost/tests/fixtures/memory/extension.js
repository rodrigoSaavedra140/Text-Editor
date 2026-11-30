exports.activate = function () {
  const hog = [];
  for (;;) hog.push(new Array(1 << 20).fill(1.5));
};
