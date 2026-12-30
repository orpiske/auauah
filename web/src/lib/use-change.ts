import { useMutation, useQueryClient } from '@tanstack/react-query'

/** Change something, then read the suggestions again. */
export function useChange<T>(change: (value: T) => Promise<void>) {
  const client = useQueryClient()
  return useMutation({
    mutationFn: change,
    onSettled: () => client.invalidateQueries({ queryKey: ['triage'] }),
  })
}
